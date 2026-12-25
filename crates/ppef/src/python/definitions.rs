//! Subjects, cases and metrics extractors written in Python, and the `Sut` and `Case` classes that declare them.

use std::rc::Rc;

use crate::host::{
    CaseDefinition, HostError, HostResult, MetricsExtractor, Sut as RunningSut, SutDefinition,
};
use crate::types::{EvaluationCase, SutRegistration, SutRole};
use futures::future::LocalBoxFuture;
use indexmap::IndexMap;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyDict;
use serde_json::{Map, Value, json};

use super::bridge::settle;
use super::hints::{Dict, Function};
use super::value::{PyValue, from_json, host_error, read};

/// The entry `name` of a dictionary, or the attribute `name` of any other object.
pub fn member<'py>(object: &Bound<'py, PyAny>, name: &str) -> PyResult<Option<Bound<'py, PyAny>>> {
    match object.cast::<PyDict>() {
        Ok(dict) => dict.get_item(name),
        Err(_) => object.getattr_opt(name),
    }
}

/// A system under test: a factory and its registration.
#[pyclass(module = "ppef", frozen)]
pub struct Sut {
    registration: SutRegistration,
    factory: Py<PyAny>,
}

#[pymethods]
impl Sut {
    /// Declare a subject.
    ///
    /// `factory(config)` is called once per run with the configuration dictionary and returns an object, or a dictionary, whose `run(inputs)` is a plain or `async` function. `role` is `primary`, `baseline` or `oracle`; `name` defaults to `id`.
    ///
    /// Raises `ValueError` for an unknown role or a configuration that is not JSON data.
    #[new]
    #[pyo3(signature = (id, factory, *, name = None, version = "1.0.0".to_owned(), role = "primary".to_owned(), config = None, tags = None, description = None))]
    #[allow(clippy::too_many_arguments)]
    fn new(
        py: Python<'_>,
        id: String,
        factory: Function,
        name: Option<String>,
        version: String,
        role: String,
        config: Option<Dict>,
        tags: Option<Vec<String>>,
        description: Option<String>,
    ) -> PyResult<Self> {
        let role: SutRole = serde_json::from_value(Value::String(role))
            .map_err(|error| PyValueError::new_err(format!("Invalid role: {error}")))?;
        let config = match config {
            Some(config) => read(config.0.bind(py), "config")?,
            None => Map::new(),
        };
        Ok(Self {
            registration: SutRegistration {
                name: name.unwrap_or_else(|| id.clone()),
                id,
                version,
                role,
                config,
                tags: tags.unwrap_or_default(),
                description,
            },
            factory: factory.0,
        })
    }

    /// The identifier.
    #[getter]
    fn id(&self) -> &str {
        &self.registration.id
    }
}

impl Sut {
    /// The definition the executor runs.
    pub fn definition(&self, py: Python<'_>) -> Rc<dyn SutDefinition<PyValue>> {
        Rc::new(Subject {
            registration: self.registration.clone(),
            factory: self.factory.clone_ref(py),
        })
    }
}

/// A subject factory with its registration.
pub struct Subject {
    pub registration: SutRegistration,
    pub factory: Py<PyAny>,
}

struct Instance(Py<PyAny>);

impl RunningSut<PyValue> for Instance {
    fn run(&self, inputs: PyValue) -> LocalBoxFuture<'_, HostResult<PyValue>> {
        Box::pin(async move {
            let returned = Python::attach(|py| {
                self.0
                    .call1(py, (inputs.0,))
                    .map_err(|error| host_error(py, error))
            });
            settle(returned).await.map(PyValue)
        })
    }
}

impl SutDefinition<PyValue> for Subject {
    fn registration(&self) -> &SutRegistration {
        &self.registration
    }

    fn create(
        &self,
        config: Option<&Map<String, Value>>,
    ) -> HostResult<Box<dyn RunningSut<PyValue>>> {
        let mut merged = self.registration.config.clone();
        if let Some(overrides) = config {
            merged.extend(overrides.clone());
        }
        Python::attach(|py| {
            let fail = |error| host_error(py, error);
            let merged = from_json(py, &Value::Object(merged)).map_err(fail)?;
            let instance = self.factory.bind(py).call1((merged,)).map_err(fail)?;
            let run = member(&instance, "run").map_err(fail)?.ok_or_else(|| {
                HostError(format!(
                    "SUT factory of {} returned no run function",
                    self.registration.id
                ))
            })?;
            Ok(Box::new(Instance(run.unbind())) as Box<dyn RunningSut<PyValue>>)
        })
    }
}

/// An evaluation case: its description and the loaders of its data.
#[pyclass(module = "ppef", frozen)]
pub struct Case {
    case: EvaluationCase,
    get_input: Py<PyAny>,
    get_inputs: Py<PyAny>,
}

#[pymethods]
impl Case {
    /// Declare a case.
    ///
    /// `get_input()` is a plain or `async` function that loads the primary resource, which may be any live object; it is called once per execution and the subject receives it as `inputs["input"]`. `get_inputs()` returns the other algorithm inputs as a dictionary. `inputs` and `expected_output` describe the case in results and must be JSON data.
    ///
    /// Raises `ValueError` when a description is not JSON data.
    #[new]
    #[pyo3(signature = (case_id, get_input, get_inputs, *, case_class = None, name = None, version = None, inputs = None, expected_output = None, tags = None))]
    #[allow(clippy::too_many_arguments)]
    fn new(
        py: Python<'_>,
        case_id: String,
        get_input: Function,
        get_inputs: Function,
        case_class: Option<String>,
        name: Option<String>,
        version: Option<String>,
        inputs: Option<Dict>,
        expected_output: Option<Dict>,
        tags: Option<Vec<String>>,
    ) -> PyResult<Self> {
        let data = |held: Option<Dict>, what: &str| -> PyResult<Option<Value>> {
            held.map(|held| read(held.0.bind(py), what)).transpose()
        };
        Ok(Self {
            case: EvaluationCase {
                case_id,
                name,
                case_class,
                inputs: data(inputs, "inputs")?.unwrap_or_else(|| json!({})),
                expected_output: data(expected_output, "expected_output")?,
                version,
                tags,
            },
            get_input: get_input.0,
            get_inputs: get_inputs.0,
        })
    }

    /// The identifier.
    #[getter]
    fn case_id(&self) -> &str {
        &self.case.case_id
    }
}

impl Case {
    /// The definition the executor runs.
    pub fn definition(&self, py: Python<'_>) -> Rc<dyn CaseDefinition<PyValue>> {
        Rc::new(Loaders {
            case: self.case.clone(),
            get_input: self.get_input.clone_ref(py),
            get_inputs: self.get_inputs.clone_ref(py),
        })
    }
}

/// A case with its loaders.
pub struct Loaders {
    pub case: EvaluationCase,
    pub get_input: Py<PyAny>,
    pub get_inputs: Py<PyAny>,
}

fn call0(function: &Py<PyAny>) -> HostResult<Py<PyAny>> {
    Python::attach(|py| function.call0(py).map_err(|error| host_error(py, error)))
}

impl CaseDefinition<PyValue> for Loaders {
    fn case(&self) -> &EvaluationCase {
        &self.case
    }

    fn get_input(&self) -> LocalBoxFuture<'_, HostResult<PyValue>> {
        Box::pin(async move { settle(call0(&self.get_input)).await.map(PyValue) })
    }

    fn get_inputs(&self) -> HostResult<PyValue> {
        call0(&self.get_inputs).map(PyValue)
    }
}

/// A metrics extractor function.
pub struct Metrics(pub Py<PyAny>);

impl MetricsExtractor<PyValue> for Metrics {
    fn extract(&self, result: &PyValue) -> HostResult<IndexMap<String, f64>> {
        Python::attach(|py| {
            let fail = |error| host_error(py, error);
            let metrics = self.0.bind(py).call1((&result.0,)).map_err(fail)?;
            let metrics = metrics.cast::<PyDict>().map_err(|_| {
                HostError("the metrics extractor must return a dict of numbers".to_owned())
            })?;
            metrics
                .iter()
                .map(|(name, number)| Ok((name.extract()?, number.extract()?)))
                .collect::<PyResult<_>>()
                .map_err(fail)
        })
    }
}
