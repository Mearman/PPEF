//! The `ppef` command line. This build's start function runs when Node executes the generated module: as the main thread it carries out the arguments, and as a worker it runs one shard.

use std::cell::RefCell;
use std::rc::Rc;

use crate::cli::{
    CliHost, Console, ModuleLoader, ModuleRequest, ShardRunner, WorkerJob, module_load_error,
    run_cli, run_worker,
};
use crate::executor::binary::ProcessRunner;
use crate::executor::platform::Platform;
use crate::executor::resources::{DEFAULT_RESOURCE_SHARE, resource_limits};
use crate::executor::shard::{Shard, ShardResponse, WORKER_TIMEOUT_MS};
use crate::executor::storage::FileSystem;
use crate::host::{CaseDefinition, HostError, HostResult, MetricsExtractor, SutDefinition};
use crate::types::SutRegistration;
use futures::channel::oneshot;
use futures::future::{LocalBoxFuture, join_all};
use js_sys::Array;
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::spawn_local;

use crate::wasm::host::{JsCaseDefinition, JsHost, JsMetrics, JsSutDefinition};
use crate::wasm::js;
use crate::wasm::platform::{self, NodeFileSystem, NodeProcessRunner, Timeout};

/// What a worker thread is started with, as JSON text.
#[derive(Serialize, Deserialize)]
struct WorkerData {
    job: WorkerJob,
    shard: Shard,
}

#[derive(Clone, Copy)]
struct NodeHost {
    /// A worker prints nothing of its own.
    silent: bool,
}

/// Write to one of the process's streams, whose writes are flushed before it exits.
fn write(stream: &str, message: &str) {
    if let Some(process) = js::process() {
        let _ = js::call(
            &js::get(&process, stream),
            "write",
            &[format!("{message}\n").into()],
        );
    }
}

impl Console for NodeHost {
    fn out(&self, message: &str) {
        if !self.silent {
            write("stdout", message);
        }
    }

    fn err(&self, message: &str) {
        if !self.silent {
            write("stderr", message);
        }
    }
}

/// The export of a user's module, loaded with `require`, which loads ES modules too.
fn load(request: &ModuleRequest) -> HostResult<JsValue> {
    let failed = |reason: HostError| module_load_error(&request.module, &reason.0);
    let module = js::builtin("node:module")?;
    let require =
        js::call(&module, "createRequire", &[request.path.as_str().into()]).map_err(failed)?;
    let exports = require
        .unchecked_ref::<js_sys::Function>()
        .call1(&JsValue::UNDEFINED, &request.path.as_str().into())
        .map_err(|error| failed(js::host_error(error)))?;
    Ok(js::get(&exports, &request.export_name))
}

fn exported_function(request: &ModuleRequest) -> HostResult<js_sys::Function> {
    load(request)?.dyn_into().map_err(|_| {
        HostError(format!(
            "Export {} from {} is not a function",
            request.export_name, request.module
        ))
    })
}

impl ModuleLoader<JsHost> for NodeHost {
    fn load_sut<'a>(
        &'a self,
        request: &'a ModuleRequest,
        registration: &'a SutRegistration,
    ) -> LocalBoxFuture<'a, HostResult<Rc<dyn SutDefinition<JsHost>>>> {
        Box::pin(async move {
            let definition = JsSutDefinition {
                registration: registration.clone(),
                factory: exported_function(request)?,
            };
            Ok(Rc::new(definition) as Rc<dyn SutDefinition<JsHost>>)
        })
    }

    fn load_case<'a>(
        &'a self,
        request: &'a ModuleRequest,
    ) -> LocalBoxFuture<'a, HostResult<Rc<dyn CaseDefinition<JsHost>>>> {
        Box::pin(async move {
            let made = exported_function(request)?
                .call0(&JsValue::UNDEFINED)
                .map_err(js::host_error)?;
            let definition = JsCaseDefinition::read(&js::settle(made).await?).map_err(|_| {
                HostError(format!(
                    "Export {} from {} is not a case definition",
                    request.export_name, request.module
                ))
            })?;
            Ok(Rc::new(definition) as Rc<dyn CaseDefinition<JsHost>>)
        })
    }

    fn load_metrics<'a>(
        &'a self,
        request: &'a ModuleRequest,
    ) -> LocalBoxFuture<'a, HostResult<Rc<dyn MetricsExtractor<JsHost>>>> {
        Box::pin(async move {
            let metrics = JsMetrics(exported_function(request)?);
            Ok(Rc::new(metrics) as Rc<dyn MetricsExtractor<JsHost>>)
        })
    }
}

/// The path of the file Node is executing, with the `bin` link resolved.
fn entry() -> HostResult<JsValue> {
    let process = js::process().ok_or_else(|| HostError("not running in Node".to_owned()))?;
    let script = js::get(&js::get(&process, "argv"), "1");
    js::call(&js::builtin("node:fs")?, "realpathSync", &[script])
}

/// Run one shard in a worker thread that executes this module.
async fn run_in_worker(job: &WorkerJob, shard: &Shard) -> ShardResponse {
    start_worker(job, shard)
        .await
        .unwrap_or_else(|error| ShardResponse::Error { error: error.0 })
}

async fn start_worker(job: &WorkerJob, shard: &Shard) -> HostResult<ShardResponse> {
    let data = serde_json::to_string(&WorkerData {
        job: job.clone(),
        shard: shard.clone(),
    })
    .map_err(|error| HostError(error.to_string()))?;
    let constructor = js::function(&js::builtin("node:worker_threads")?, "Worker")?;
    let options = js::object(&[("workerData", data.into())]);
    let worker: JsValue =
        js_sys::Reflect::construct(&constructor, &Array::of2(&entry()?, &options))
            .map_err(js::host_error)?;

    let (done, finished) = oneshot::channel::<Result<String, String>>();
    let done = Rc::new(RefCell::new(Some(done)));
    let listen = |event: &str, outcome: fn(JsValue) -> Result<String, String>| {
        let done = Rc::clone(&done);
        let listener = Closure::<dyn FnMut(JsValue)>::new(move |value: JsValue| {
            if let Some(sender) = done.borrow_mut().take() {
                let _ = sender.send(outcome(value));
            }
        });
        js::call(&worker, "on", &[event.into(), listener.as_ref().clone()]).map(|_| listener)
    };
    let _message = listen("message", |value| Ok(value.as_string().unwrap_or_default()))?;
    let _error = listen("error", |error| Err(js::message(&error)))?;
    let _exit = listen("exit", |code| {
        Err(format!(
            "Worker stopped with exit code {}",
            code.as_f64().unwrap_or(-1.0)
        ))
    })?;

    let timeout = Timeout::new(WORKER_TIMEOUT_MS);
    let outcome = match futures::future::select(finished, timeout.fired()).await {
        futures::future::Either::Left((outcome, _)) => {
            outcome.unwrap_or_else(|_| Err("Worker was lost".to_owned()))
        }
        futures::future::Either::Right(_) => Err("Worker timed out".to_owned()),
    };
    let _ = js::call(&worker, "removeAllListeners", &[]);
    js::settle(js::call(&worker, "terminate", &[])?).await?;
    let text = outcome.map_err(HostError)?;
    serde_json::from_str(&text).map_err(|error| HostError(error.to_string()))
}

impl ShardRunner for NodeHost {
    fn max_workers(&self) -> usize {
        let number = |method: &str| {
            js::builtin("node:os")
                .and_then(|os| js::call(&os, method, &[]))
                .ok()
                .and_then(|value| value.as_f64())
                .unwrap_or(1.0)
        };
        resource_limits(
            DEFAULT_RESOURCE_SHARE,
            number("availableParallelism") as usize,
            number("totalmem") as u64,
            None,
        )
        .max_workers
    }

    fn run_shards<'a>(
        &'a self,
        job: &'a WorkerJob,
        shards: &'a [Shard],
    ) -> LocalBoxFuture<'a, HostResult<Vec<ShardResponse>>> {
        Box::pin(
            async move { Ok(join_all(shards.iter().map(|shard| run_in_worker(job, shard))).await) },
        )
    }
}

impl CliHost<JsHost> for NodeHost {
    fn file_system(&self) -> Rc<dyn FileSystem> {
        Rc::new(NodeFileSystem)
    }

    fn platform(&self) -> Platform {
        platform::platform()
    }

    fn process_runner(&self) -> Rc<dyn ProcessRunner> {
        Rc::new(NodeProcessRunner)
    }

    fn resolve(&self, base: Option<&str>, path: &str) -> String {
        let segments: Vec<JsValue> = base
            .into_iter()
            .chain([path])
            .map(JsValue::from_str)
            .collect();
        js::builtin("node:path")
            .and_then(|module| js::call(&module, "resolve", &segments))
            .ok()
            .and_then(|resolved| resolved.as_string())
            .unwrap_or_else(|| path.to_owned())
    }

    fn parent(&self, path: &str) -> String {
        js::builtin("node:path")
            .and_then(|module| js::call(&module, "dirname", &[path.into()]))
            .ok()
            .and_then(|parent| parent.as_string())
            .unwrap_or_else(|| ".".to_owned())
    }
}

async fn serve(threads: JsValue) -> HostResult<()> {
    let data = js::get(&threads, "workerData")
        .as_string()
        .ok_or_else(|| HostError("no work".to_owned()))?;
    let data: WorkerData =
        serde_json::from_str(&data).map_err(|error| HostError(error.to_string()))?;
    let response = run_worker::<JsHost>(&NodeHost { silent: true }, &data.job, &data.shard).await;
    let response =
        serde_json::to_string(&response).map_err(|error| HostError(error.to_string()))?;
    js::call(
        &js::get(&threads, "parentPort"),
        "postMessage",
        &[response.into()],
    )?;
    Ok(())
}

async fn command(process: JsValue) {
    let arguments: Array = js::get(&process, "argv").unchecked_into();
    let arguments: Vec<String> = arguments
        .iter()
        .skip(2)
        .filter_map(|argument| argument.as_string())
        .collect();
    let status = run_cli::<JsHost>(&arguments, &NodeHost { silent: false }).await;
    // Leaving the process to end by itself lets piped output drain.
    js::set(&process, "exitCode", &JsValue::from(status));
}

#[wasm_bindgen(start)]
fn start() {
    let Ok(threads) = js::builtin("node:worker_threads") else {
        return;
    };
    let Some(process) = js::process() else {
        return;
    };
    if js::get(&threads, "isMainThread").is_truthy() {
        spawn_local(command(process));
    } else {
        spawn_local(async move {
            if let Err(error) = serve(threads).await {
                write("stderr", &error.0);
            }
        });
    }
}
