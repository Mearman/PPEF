//! Python objects as the core's host values, and the conversions between Python and JSON.

use std::collections::HashSet;

use crate::host::{HostError, HostValue};
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyFloat, PyInt, PyList, PyString, PyTuple};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Number, Value};

/// A Python object handed between the core and subjects, cases and metrics extractors. Cloning shares the object.
pub struct PyValue(pub Py<PyAny>);

impl Clone for PyValue {
    fn clone(&self) -> Self {
        Python::attach(|py| Self(self.0.clone_ref(py)))
    }
}

/// The message of a Python exception, as `str(exception)` gives it, or the exception's type name when that is empty.
pub fn host_error(py: Python<'_>, error: PyErr) -> HostError {
    let value = error.value(py);
    let message = value.str().map(|text| text.to_string()).unwrap_or_default();
    if message.is_empty() {
        HostError(error.get_type(py).to_string())
    } else {
        HostError(message)
    }
}

/// The JSON form of `object`: `None`, booleans, numbers, strings, lists, tuples and string-keyed dictionaries. A non-finite float is `null`, as in a results file.
///
/// Gives `None` for anything else, including a structure that contains itself.
fn to_json_within(object: &Bound<'_, PyAny>, open: &mut HashSet<usize>) -> Option<Value> {
    if object.is_none() {
        return Some(Value::Null);
    }
    // `bool` is a subclass of `int`, so it is tested first.
    if let Ok(flag) = object.cast::<PyBool>() {
        return Some(Value::Bool(flag.is_true()));
    }
    if object.cast::<PyInt>().is_ok() {
        return object
            .extract::<i64>()
            .map(Value::from)
            .or_else(|_| object.extract::<u64>().map(Value::from))
            .ok()
            .or_else(|| {
                let float = object.extract::<f64>().ok()?;
                Number::from_f64(float).map(Value::Number)
            });
    }
    if let Ok(float) = object.cast::<PyFloat>() {
        return Some(Number::from_f64(float.value()).map_or(Value::Null, Value::Number));
    }
    if let Ok(text) = object.cast::<PyString>() {
        return Some(Value::String(text.to_str().ok()?.to_owned()));
    }
    let identity = object.as_ptr() as usize;
    if !open.insert(identity) {
        return None;
    }
    let converted = if let Ok(dict) = object.cast::<PyDict>() {
        dict.iter()
            .map(|(key, entry)| {
                let key = key.cast::<PyString>().ok()?.to_str().ok()?.to_owned();
                Some((key, to_json_within(&entry, open)?))
            })
            .collect::<Option<Map<String, Value>>>()
            .map(Value::Object)
    } else if let Ok(list) = object.cast::<PyList>() {
        list.iter()
            .map(|entry| to_json_within(&entry, open))
            .collect::<Option<Vec<_>>>()
            .map(Value::Array)
    } else if let Ok(tuple) = object.cast::<PyTuple>() {
        tuple
            .iter()
            .map(|entry| to_json_within(&entry, open))
            .collect::<Option<Vec<_>>>()
            .map(Value::Array)
    } else {
        None
    };
    open.remove(&identity);
    converted
}

/// The JSON form of `object`, when it has one.
pub fn to_json(object: &Bound<'_, PyAny>) -> Option<Value> {
    to_json_within(object, &mut HashSet::new())
}

/// The Python object for a JSON value.
pub fn from_json<'py>(py: Python<'py>, value: &Value) -> PyResult<Bound<'py, PyAny>> {
    Ok(match value {
        Value::Null => py.None().into_bound(py),
        Value::Bool(flag) => PyBool::new(py, *flag).to_owned().into_any(),
        Value::Number(number) => {
            if let Some(integer) = number.as_i64() {
                integer.into_pyobject(py)?.into_any()
            } else if let Some(integer) = number.as_u64() {
                integer.into_pyobject(py)?.into_any()
            } else {
                PyFloat::new(py, number.as_f64().unwrap_or(f64::NAN)).into_any()
            }
        }
        Value::String(text) => PyString::new(py, text).into_any(),
        Value::Array(items) => {
            let list = PyList::empty(py);
            for item in items {
                list.append(from_json(py, item)?)?;
            }
            list.into_any()
        }
        Value::Object(map) => {
            let dict = PyDict::new(py);
            for (key, entry) in map {
                dict.set_item(key, from_json(py, entry)?)?;
            }
            dict.into_any()
        }
    })
}

/// Read a Python object as the type `what` names.
///
/// # Errors
/// `ValueError` naming `what` when the object has no JSON form or the wrong shape.
pub fn read<T: DeserializeOwned>(object: &Bound<'_, PyAny>, what: &str) -> PyResult<T> {
    let value =
        to_json(object).ok_or_else(|| PyValueError::new_err(format!("{what} is not JSON data")))?;
    serde_json::from_value(value)
        .map_err(|error| PyValueError::new_err(format!("Invalid {what}: {error}")))
}

/// The Python form of anything that serialises to JSON; non-finite numbers become `None`.
pub fn write<'py, T: Serialize + ?Sized>(
    py: Python<'py>,
    value: &T,
) -> PyResult<Bound<'py, PyAny>> {
    let value =
        serde_json::to_value(value).map_err(|error| PyValueError::new_err(error.to_string()))?;
    from_json(py, &value)
}

/// `inputs` as a new dictionary when it is one whose `expander` is `None`, with `resource` in its place.
fn filled<'py>(
    inputs: &Bound<'py, PyAny>,
    resource: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    if let Ok(dict) = inputs.cast::<PyDict>()
        && dict
            .get_item("expander")?
            .is_some_and(|held| held.is_none())
    {
        let copy = dict.copy()?;
        copy.set_item("expander", resource)?;
        return Ok(copy.into_any());
    }
    Ok(inputs.clone())
}

/// A copy of `inputs`, or an empty dictionary when it is not one, with `input` set to `resource`. The values are shared, not copied, so live objects arrive as they are.
fn combined<'py>(
    inputs: &Bound<'py, PyAny>,
    resource: &Bound<'py, PyAny>,
) -> PyResult<Bound<'py, PyAny>> {
    let filled = filled(inputs, resource)?;
    let dict = match filled.cast::<PyDict>() {
        Ok(dict) => dict.copy()?,
        Err(_) => PyDict::new(inputs.py()),
    };
    dict.set_item("input", resource)?;
    Ok(dict.into_any())
}

impl HostValue for PyValue {
    fn to_json(&self) -> Option<Value> {
        Python::attach(|py| to_json(self.0.bind(py)))
    }

    fn from_json(value: &Value) -> Self {
        Python::attach(|py| {
            // Building dictionaries, lists and scalars fails only when Python is out of memory, for which the trait has no error to give.
            Self(match from_json(py, value) {
                Ok(object) => object.unbind(),
                Err(error) => {
                    error.print(py);
                    py.None()
                }
            })
        })
    }

    fn fill_expander(inputs: &Self, resource: &Self) -> Self {
        Python::attach(|py| match filled(inputs.0.bind(py), resource.0.bind(py)) {
            Ok(object) => Self(object.unbind()),
            Err(error) => {
                error.print(py);
                inputs.clone()
            }
        })
    }

    fn combine(inputs: &Self, resource: &Self) -> Self {
        Python::attach(
            |py| match combined(inputs.0.bind(py), resource.0.bind(py)) {
                Ok(object) => Self(object.unbind()),
                Err(error) => {
                    error.print(py);
                    inputs.clone()
                }
            },
        )
    }
}
