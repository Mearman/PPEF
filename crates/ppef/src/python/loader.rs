//! Loading subjects, cases and metrics extractors from `.py` files named by an experiment configuration.

use std::rc::Rc;

use crate::cli::{ModuleRequest, module_load_error};
use crate::host::{CaseDefinition, HostError, HostResult, MetricsExtractor, SutDefinition};
use crate::types::SutRegistration;
use pyo3::prelude::*;

use super::definitions::{Case, Loaders, Metrics, Subject, member};
use super::value::{PyValue, host_error, read};

/// Import the file at `path` once per process. Its module name is derived from the whole path, so files of the same name in different directories stay apart.
fn import<'py>(py: Python<'py>, path: &str) -> PyResult<Bound<'py, PyAny>> {
    let name: String = std::iter::once("ppef_module_".to_owned())
        .chain(path.bytes().map(|byte| {
            if byte.is_ascii_alphanumeric() {
                char::from(byte).to_string()
            } else {
                format!("_{byte:02x}")
            }
        }))
        .collect();
    let modules = py.import("sys")?.getattr("modules")?;
    if let Ok(module) = modules.get_item(&name) {
        return Ok(module);
    }
    let util = py.import("importlib.util")?;
    let spec = util.call_method1("spec_from_file_location", (&name, path))?;
    if spec.is_none() {
        return Err(pyo3::exceptions::PyImportError::new_err(
            "not a Python source file",
        ));
    }
    let module = util.call_method1("module_from_spec", (&spec,))?;
    // Registered before execution so that dataclasses and pickling can find the module.
    modules.set_item(&name, &module)?;
    if let Err(error) = spec
        .getattr("loader")?
        .call_method1("exec_module", (&module,))
    {
        modules.del_item(&name)?;
        return Err(error);
    }
    Ok(module)
}

/// The function `request` names.
fn export<'py>(py: Python<'py>, request: &ModuleRequest) -> HostResult<Bound<'py, PyAny>> {
    let module = import(py, &request.path)
        .map_err(|error| module_load_error(&request.module, &host_error(py, error).0))?;
    let export = module
        .getattr_opt(request.export_name.as_str())
        .map_err(|error| host_error(py, error))?
        .ok_or_else(|| {
            HostError(format!(
                "Export \"{}\" not found in {}",
                request.export_name, request.module
            ))
        })?;
    if export.is_callable() {
        Ok(export)
    } else {
        Err(HostError(format!(
            "Export \"{}\" in {} is not callable",
            request.export_name, request.module
        )))
    }
}

/// A subject factory.
pub fn sut(
    request: &ModuleRequest,
    registration: &SutRegistration,
) -> HostResult<Rc<dyn SutDefinition<PyValue>>> {
    Python::attach(|py| {
        Ok(Rc::new(Subject {
            registration: registration.clone(),
            factory: export(py, request)?.unbind(),
        }) as Rc<dyn SutDefinition<PyValue>>)
    })
}

/// A case: the export returns a `ppef.Case`, or a value with `case`, `getInput` and `getInputs`.
pub fn case(request: &ModuleRequest) -> HostResult<Rc<dyn CaseDefinition<PyValue>>> {
    Python::attach(|py| {
        let fail = |error| host_error(py, error);
        let made = export(py, request)?.call0().map_err(fail)?;
        if let Ok(case) = made.cast::<Case>() {
            return Ok(case.get().definition(py));
        }
        let missing = |what: &str| {
            HostError(format!(
                "Export \"{}\" in {} does not return a valid case definition. Missing {what}.",
                request.export_name, request.module
            ))
        };
        let case = member(&made, "case")
            .map_err(fail)?
            .ok_or_else(|| missing("case"))?;
        if member(&case, "caseId").map_err(fail)?.is_none() {
            return Err(missing("case.caseId"));
        }
        let loader = |name: &str| -> HostResult<Py<PyAny>> {
            member(&made, name)
                .map_err(fail)?
                .filter(Bound::is_callable)
                .map(Bound::unbind)
                .ok_or_else(|| missing(&format!("{name} function")))
        };
        Ok(Rc::new(Loaders {
            get_input: loader("getInput")?,
            get_inputs: loader("getInputs")?,
            case: read(&case, "case").map_err(fail)?,
        }) as Rc<dyn CaseDefinition<PyValue>>)
    })
}

/// A metrics extractor.
pub fn metrics(request: &ModuleRequest) -> HostResult<Rc<dyn MetricsExtractor<PyValue>>> {
    Python::attach(|py| {
        Ok(Rc::new(Metrics(export(py, request)?.unbind())) as Rc<dyn MetricsExtractor<PyValue>>)
    })
}
