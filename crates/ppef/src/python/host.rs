//! The command line's environment in Python: `sys.stdout` and `sys.stderr`, `.py` modules, and worker processes.

use std::path::PathBuf;
use std::rc::Rc;

use crate::cli::{
    CliHost, Console, ModuleLoader, ModuleRequest, NativeHost, ShardRunner, WorkerJob, run_worker,
};
use crate::executor::binary::ProcessRunner;
use crate::executor::platform::{Clock, Platform, SystemClock, ThreadTimer, Timer};
use crate::executor::shard::{Shard, ShardResponse, WORKER_TIMEOUT_MS};
use crate::executor::storage::FileSystem;
use crate::host::{CaseDefinition, HostError, HostResult, MetricsExtractor, SutDefinition};
use crate::types::SutRegistration;
use futures::future::LocalBoxFuture;
use pyo3::exceptions::{PyEOFError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyDict;
use serde_json::Value;

use super::bridge::block_on;
use super::hints::Any;
use super::loader;
use super::value::{PyValue, host_error};

/// How often the parent looks for a finished worker.
const POLL_INTERVAL_MS: u64 = 10;

/// Writes to Python's current `sys.stdout` and `sys.stderr`, or nowhere in a worker.
#[derive(Clone, Copy)]
pub struct PyConsole {
    silent: bool,
}

impl PyConsole {
    fn write(self, stream: &str, message: &str) {
        if self.silent {
            return;
        }
        Python::attach(|py| {
            // A closed pipe leaves nowhere to report the failure to.
            let _ = py.import("sys").and_then(|sys| {
                sys.getattr(stream)?
                    .call_method1("write", (format!("{message}\n"),))
            });
        });
    }
}

impl Console for PyConsole {
    fn out(&self, message: &str) {
        self.write("stdout", message);
    }

    fn err(&self, message: &str) {
        self.write("stderr", message);
    }
}

/// The host of the Python package. The filesystem, processes and paths are those of the native binary.
pub struct PyHost {
    native: NativeHost<PyConsole>,
}

impl PyHost {
    /// A host for the current working directory; a silent one prints nothing.
    pub fn new(silent: bool) -> PyResult<Self> {
        let directory: PathBuf = std::env::current_dir()?;
        Ok(Self {
            native: NativeHost::new(PyConsole { silent }, directory),
        })
    }

    fn native(&self) -> &dyn CliHost<Value> {
        &self.native
    }
}

impl Console for PyHost {
    fn out(&self, message: &str) {
        self.native().out(message);
    }

    fn err(&self, message: &str) {
        self.native().err(message);
    }
}

impl ModuleLoader<PyValue> for PyHost {
    fn load_sut<'a>(
        &'a self,
        request: &'a ModuleRequest,
        registration: &'a SutRegistration,
    ) -> LocalBoxFuture<'a, HostResult<Rc<dyn SutDefinition<PyValue>>>> {
        Box::pin(async move { loader::sut(request, registration) })
    }

    fn load_case<'a>(
        &'a self,
        request: &'a ModuleRequest,
    ) -> LocalBoxFuture<'a, HostResult<Rc<dyn CaseDefinition<PyValue>>>> {
        Box::pin(async move { loader::case(request) })
    }

    fn load_metrics<'a>(
        &'a self,
        request: &'a ModuleRequest,
    ) -> LocalBoxFuture<'a, HostResult<Rc<dyn MetricsExtractor<PyValue>>>> {
        Box::pin(async move { loader::metrics(request) })
    }
}

/// One worker process and the receiving end of its pipe. Dropping it kills a worker that has not answered.
struct Worker {
    process: Py<PyAny>,
    receiver: Py<PyAny>,
    response: Option<ShardResponse>,
}

impl Worker {
    fn start(py: Python<'_>, context: &Bound<'_, PyAny>, job: &str, shard: &str) -> PyResult<Self> {
        let options = PyDict::new(py);
        options.set_item("duplex", false)?;
        let (receiver, sender): (Py<PyAny>, Py<PyAny>) =
            context.call_method("Pipe", (), Some(&options))?.extract()?;
        let options = PyDict::new(py);
        options.set_item("target", py.import("ppef")?.getattr("run_worker_process")?)?;
        options.set_item("args", (job, shard, &sender))?;
        let process = context.call_method("Process", (), Some(&options))?;
        process.call_method0("start")?;
        // The parent's copy is closed so that a worker that dies is seen as the end of the pipe.
        sender.call_method0(py, "close")?;
        Ok(Self {
            process: process.unbind(),
            receiver,
            response: None,
        })
    }

    /// Take the worker's answer if it has one, or the reason it will never have one.
    fn poll(&mut self, py: Python<'_>, expired: bool) -> PyResult<()> {
        if self.receiver.call_method0(py, "poll")?.extract(py)? {
            let received = self.receiver.call_method0(py, "recv");
            self.process.call_method0(py, "join")?;
            self.response = Some(match received {
                Ok(text) => serde_json::from_str(&text.extract::<String>(py)?)
                    .map_err(|error| PyValueError::new_err(error.to_string()))?,
                Err(error) if error.is_instance_of::<PyEOFError>(py) => ShardResponse::Error {
                    error: format!(
                        "Worker exited with code {}",
                        self.process.getattr(py, "exitcode")?.bind(py)
                    ),
                },
                Err(error) => return Err(error),
            });
        } else if expired {
            self.stop(py)?;
            self.response = Some(ShardResponse::Error {
                error: format!("Worker timed out after {WORKER_TIMEOUT_MS} ms"),
            });
        }
        Ok(())
    }

    fn stop(&self, py: Python<'_>) -> PyResult<()> {
        self.process.call_method0(py, "kill")?;
        self.process.call_method0(py, "join")?;
        Ok(())
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        if self.response.is_none() {
            Python::attach(|py| {
                if let Err(error) = self.stop(py) {
                    error.print(py);
                }
            });
        }
    }
}

impl ShardRunner for PyHost {
    fn max_workers(&self) -> usize {
        self.native().max_workers()
    }

    fn run_shards<'a>(
        &'a self,
        job: &'a WorkerJob,
        shards: &'a [Shard],
    ) -> LocalBoxFuture<'a, HostResult<Vec<ShardResponse>>> {
        Box::pin(async move {
            let invalid = |error: serde_json::Error| HostError(error.to_string());
            let job = serde_json::to_string(job).map_err(invalid)?;
            let shards = shards
                .iter()
                .map(serde_json::to_string)
                .collect::<Result<Vec<_>, _>>()
                .map_err(invalid)?;
            let mut workers = Python::attach(|py| {
                // Spawned rather than forked: the parent holds an event loop thread, and Windows has no fork.
                let context = py
                    .import("multiprocessing")
                    .and_then(|module| module.call_method1("get_context", ("spawn",)))
                    .map_err(|error| host_error(py, error))?;
                shards
                    .iter()
                    .map(|shard| {
                        Worker::start(py, &context, &job, shard)
                            .map_err(|error| host_error(py, error))
                    })
                    .collect::<HostResult<Vec<_>>>()
            })?;
            let clock = SystemClock;
            let deadline = clock.monotonic_ms() + WORKER_TIMEOUT_MS as f64;
            while workers.iter().any(|worker| worker.response.is_none()) {
                ThreadTimer.sleep(POLL_INTERVAL_MS).await;
                let expired = clock.monotonic_ms() > deadline;
                Python::attach(|py| {
                    workers
                        .iter_mut()
                        .filter(|worker| worker.response.is_none())
                        .try_for_each(|worker| worker.poll(py, expired))
                        .map_err(|error| host_error(py, error))
                })?;
            }
            Ok(workers
                .iter_mut()
                .filter_map(|worker| worker.response.clone())
                .collect())
        })
    }
}

impl CliHost<PyValue> for PyHost {
    fn file_system(&self) -> Rc<dyn FileSystem> {
        self.native().file_system()
    }

    fn platform(&self) -> Platform {
        self.native().platform()
    }

    fn process_runner(&self) -> Rc<dyn ProcessRunner> {
        self.native().process_runner()
    }

    fn resolve(&self, base: Option<&str>, path: &str) -> String {
        self.native().resolve(base, path)
    }

    fn parent(&self, path: &str) -> String {
        self.native().parent(path)
    }
}

/// The body of a worker process that `ppef` starts; not for direct use.
///
/// `job` and `shard` are JSON, and the shard's response is sent as JSON through `connection`.
#[pyfunction]
pub fn run_worker_process(py: Python<'_>, job: &str, shard: &str, connection: Any) -> PyResult<()> {
    let invalid = |error: serde_json::Error| PyValueError::new_err(error.to_string());
    let job: WorkerJob = serde_json::from_str(job).map_err(invalid)?;
    let shard: Shard = serde_json::from_str(shard).map_err(invalid)?;
    let host = PyHost::new(true)?;
    let response = block_on(py, run_worker::<PyValue>(&host, &job, &shard))?;
    let response = serde_json::to_string(&response).map_err(invalid)?;
    connection.0.call_method1(py, "send", (response,))?;
    connection.0.call_method0(py, "close")?;
    Ok(())
}
