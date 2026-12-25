//! Running experiments: from Python objects, from a configuration file and as the command line.

use std::rc::Rc;

use crate::cli::{load_config, load_definitions, worker_job};
use crate::executor::platform::Platform;
use crate::executor::{Definitions, Executor, ExecutorConfig, RunObserver};
use crate::host::HostResult;
use crate::registry::{CaseRegistry, RegistryError, SutRegistry};
use crate::schemas::JsonSchemaCompiler;
use crate::types::EvaluationResult;
use futures::future::LocalBoxFuture;
use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyList;

use super::bridge::block_on;
use super::definitions::{Case, Metrics, Sut};
use super::hints::{Dict, Dicts, FsPath, Function};
use super::host::PyHost;
use super::value::{PyValue, host_error, write};

fn platform() -> Platform {
    Platform {
        schemas: Some(Rc::new(JsonSchemaCompiler)),
        ..Platform::native()
    }
}

/// Passes each successful result to a Python function.
struct Notify(Option<Py<PyAny>>);

impl RunObserver for Notify {
    fn on_result<'a>(&'a self, result: &'a EvaluationResult) -> LocalBoxFuture<'a, HostResult<()>> {
        Box::pin(async move {
            let Some(function) = &self.0 else {
                return Ok(());
            };
            Python::attach(|py| {
                write(py, result)
                    .and_then(|result| function.call1(py, (result,)))
                    .map(drop)
                    .map_err(|error| host_error(py, error))
            })
        })
    }
}

fn execute(
    py: Python<'_>,
    config: ExecutorConfig,
    definitions: &Definitions<PyValue>,
    observer: &Notify,
) -> PyResult<Py<PyAny>> {
    let executor = Executor::new(config, platform())
        .map_err(|error| PyValueError::new_err(error.to_string()))?;
    let summary = block_on(py, executor.execute(definitions, None, observer))?
        .map_err(|error| PyRuntimeError::new_err(error.to_string()))?;
    Ok(write(py, &summary)?.unbind())
}

/// The definitions of Python objects, in order, refusing a repeated identifier.
fn definitions(
    py: Python<'_>,
    suts: &[Py<Sut>],
    cases: &[Py<Case>],
    metrics: Function,
) -> PyResult<Definitions<PyValue>> {
    let repeated = |error: RegistryError| PyValueError::new_err(error.to_string());
    let mut sut_registry = SutRegistry::new();
    for sut in suts {
        sut_registry
            .register(sut.get().definition(py))
            .map_err(repeated)?;
    }
    let mut case_registry = CaseRegistry::new();
    for case in cases {
        case_registry
            .register(case.get().definition(py))
            .map_err(repeated)?;
    }
    Ok(Definitions {
        suts: sut_registry.definitions(),
        cases: case_registry.definitions(),
        metrics: Rc::new(Metrics(metrics.0)),
    })
}

/// Run every subject against every case, in this process, and return the summary.
///
/// The summary holds `totalRuns`, `successfulRuns`, `failedRuns`, `elapsedMs`, `results` and `errors`, in the shape of a results file. `metrics(result)` returns a dictionary of numbers. `concurrency` runs that many `async` subjects at a time; plain functions run one after another. `timeout_ms` bounds each `async` run and resource load (0 disables it) and cannot interrupt a plain function. `on_result` is called with each successful result.
///
/// Raises `ValueError` for repeated identifiers or an invalid setting, and `RuntimeError` for a failed run when `continue_on_error` is false.
#[pyfunction]
#[pyo3(signature = (suts, cases, metrics, *, repetitions = None, concurrency = None, timeout_ms = None, seed_base = None, continue_on_error = None, collect_provenance = None, input_schema = None, output_schema = None, on_result = None))]
#[allow(clippy::too_many_arguments)]
pub fn run_experiment(
    py: Python<'_>,
    suts: Vec<Py<Sut>>,
    cases: Vec<Py<Case>>,
    metrics: Function,
    repetitions: Option<u32>,
    concurrency: Option<usize>,
    timeout_ms: Option<u64>,
    seed_base: Option<f64>,
    continue_on_error: Option<bool>,
    collect_provenance: Option<bool>,
    input_schema: Option<Dict>,
    output_schema: Option<Dict>,
    on_result: Option<Function>,
) -> PyResult<Dict> {
    let defaults = ExecutorConfig::default();
    let schema = |held: Option<Dict>, what: &str| {
        held.map(|held| super::value::read(held.0.bind(py), what))
            .transpose()
    };
    let config = ExecutorConfig {
        repetitions: repetitions.unwrap_or(defaults.repetitions),
        concurrency: concurrency.or(defaults.concurrency),
        timeout_ms: timeout_ms.unwrap_or(defaults.timeout_ms),
        seed_base: seed_base.unwrap_or(defaults.seed_base),
        continue_on_error: continue_on_error.unwrap_or(defaults.continue_on_error),
        collect_provenance: collect_provenance.unwrap_or(defaults.collect_provenance),
        input_schema: schema(input_schema, "input_schema")?,
        output_schema: schema(output_schema, "output_schema")?,
        ..defaults
    };
    let definitions = definitions(py, &suts, &cases, metrics)?;
    execute(
        py,
        config,
        &definitions,
        &Notify(on_result.map(|held| held.0)),
    )
    .map(Dict)
}

/// The runs `run_experiment` would make, each with its deterministic `runId`, without running anything.
#[pyfunction]
#[pyo3(signature = (suts, cases, *, repetitions = None, seed_base = None))]
pub fn plan_experiment(
    py: Python<'_>,
    suts: Vec<Py<Sut>>,
    cases: Vec<Py<Case>>,
    repetitions: Option<u32>,
    seed_base: Option<f64>,
) -> PyResult<Dicts> {
    let defaults = ExecutorConfig::default();
    let config = ExecutorConfig {
        repetitions: repetitions.unwrap_or(defaults.repetitions),
        seed_base: seed_base.unwrap_or(defaults.seed_base),
        ..defaults
    };
    // Planning calls no extractor, so any object stands in for it.
    let definitions = definitions(py, &suts, &cases, Function(py.None()))?;
    let executor = Executor::<PyValue>::new(config, platform())
        .map_err(|error| PyValueError::new_err(error.to_string()))?;
    let planned = executor.plan(&definitions.suts, &definitions.cases);
    Ok(Dicts(write(py, &planned)?.unbind()))
}

/// Run the experiment of a configuration file in this process and return the summary, without writing result files or running its evaluators. Module paths are relative to the file.
///
/// Raises `RuntimeError` when the file or a module cannot be loaded.
#[pyfunction]
#[pyo3(signature = (path, *, concurrency = None, on_result = None))]
pub fn run_config(
    py: Python<'_>,
    path: FsPath,
    concurrency: Option<i64>,
    on_result: Option<Function>,
) -> PyResult<Dict> {
    let path: String = py
        .import("os")?
        .call_method1("fsdecode", (path.0,))?
        .extract()?;
    let host = PyHost::new(false)?;
    let failed = |error: crate::host::HostError| PyRuntimeError::new_err(error.0);
    let (job, definitions) = block_on(py, async {
        let loaded = load_config::<PyValue>(&host, &path).await?;
        let job = worker_job(&loaded, concurrency)?;
        let definitions = load_definitions::<PyValue>(&host, &job).await?;
        HostResult::Ok((job, definitions))
    })?
    .map_err(failed)?;
    execute(
        py,
        job.executor,
        &definitions,
        &Notify(on_result.map(|held| held.0)),
    )
    .map(Dict)
}

/// Carry out a `ppef` command line, given without the program name, and return its exit status.
///
/// `run` executes in spawned worker processes unless `--unsafe-in-process` is given, so a script that calls this must guard its entry point with `if __name__ == "__main__":`.
#[pyfunction]
pub fn run_cli(py: Python<'_>, args: Vec<String>) -> PyResult<u8> {
    let host = PyHost::new(false)?;
    let status = block_on(py, crate::cli::run_cli::<PyValue>(&args, &host))?;
    let sys = py.import("sys")?;
    for stream in ["stdout", "stderr"] {
        sys.getattr(stream)?.call_method0("flush")?;
    }
    Ok(status)
}

/// The `ppef` console script: [`run_cli`] on `sys.argv`.
#[pyfunction]
pub fn main(py: Python<'_>) -> PyResult<u8> {
    let argv = py.import("sys")?.getattr("argv")?;
    let args: Vec<String> = argv.cast::<PyList>()?.extract()?;
    run_cli(py, args.into_iter().skip(1).collect())
}
