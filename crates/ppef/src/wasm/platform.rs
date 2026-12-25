//! Clocks, timers, provenance, memory, files, git and processes of whichever JavaScript runtime is running.

use std::cell::RefCell;
use std::rc::Rc;

use crate::executor::binary::{ProcessError, ProcessOutput, ProcessRequest, ProcessRunner};
use crate::executor::checkpoint::CheckpointData;
use crate::executor::memory::{MemoryProbe, MemoryUsage};
use crate::executor::platform::{Clock, GitState, Logger, Platform, ProvenanceSource, Timer};
use crate::executor::storage::{CheckpointStorage, FileSystem};
use crate::host::{HostError, HostResult};
use crate::schemas::JsonSchemaCompiler;
use futures::channel::oneshot;
use futures::future::LocalBoxFuture;
use indexmap::IndexMap;
use js_sys::{Array, Function, Promise};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

use crate::wasm::js;

struct JsClock;

impl Clock for JsClock {
    fn epoch_ms(&self) -> f64 {
        js_sys::Date::now()
    }

    fn monotonic_ms(&self) -> f64 {
        js::global("performance")
            .and_then(|performance| js::call(&performance, "now", &[]).ok()?.as_f64())
            .unwrap_or_else(js_sys::Date::now)
    }
}

/// A pending `setTimeout`, cleared when dropped so that it does not keep the process alive.
pub(crate) struct Timeout {
    handle: JsValue,
    promise: Promise,
}

impl Timeout {
    /// Resolves when the time has passed.
    pub(crate) fn fired(&self) -> JsFuture {
        JsFuture::from(self.promise.clone())
    }

    pub(crate) fn new(ms: u64) -> Self {
        let handle = Rc::new(RefCell::new(JsValue::UNDEFINED));
        let started = Rc::clone(&handle);
        let fired = Promise::new(&mut move |resolve, _| {
            if let Some(set) = js::global("setTimeout").and_then(|f| f.dyn_into::<Function>().ok())
            {
                let id = set.call2(&JsValue::UNDEFINED, &resolve, &JsValue::from_f64(ms as f64));
                *started.borrow_mut() = id.unwrap_or(JsValue::UNDEFINED);
            }
        });
        let handle = handle.borrow().clone();
        Self {
            handle,
            promise: fired,
        }
    }
}

impl Drop for Timeout {
    fn drop(&mut self) {
        if let Some(clear) = js::global("clearTimeout").and_then(|f| f.dyn_into::<Function>().ok())
        {
            let _ = clear.call1(&JsValue::UNDEFINED, &self.handle);
        }
    }
}

struct JsTimer;

impl Timer for JsTimer {
    fn sleep(&self, ms: u64) -> LocalBoxFuture<'static, ()> {
        let timeout = Timeout::new(ms);
        Box::pin(async move {
            let _ = timeout.fired().await;
        })
    }
}

/// The standard output of `git`, run in `directory` (the working directory when `None`).
fn git(directory: Option<&str>, arguments: &[&str], input: Option<&str>) -> HostResult<String> {
    let child_process = js::builtin("node:child_process")?;
    let arguments: Array = arguments.iter().map(|a| JsValue::from_str(a)).collect();
    let environment = js::process().map_or(JsValue::UNDEFINED, |process| js::get(&process, "env"));
    let environment = js::object(&[]).tap_assign(&environment);
    for variable in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
    ] {
        let _ = js_sys::Reflect::delete_property(
            environment.unchecked_ref::<js_sys::Object>(),
            &variable.into(),
        );
    }
    let options = js::object(&[
        ("encoding", "utf8".into()),
        ("env", environment),
        (
            "stdio",
            Array::of3(&"pipe".into(), &"pipe".into(), &"pipe".into()).into(),
        ),
    ]);
    if let Some(directory) = directory {
        js::set(&options, "cwd", &directory.into());
    }
    if let Some(input) = input {
        js::set(&options, "input", &input.into());
    }
    js::call(
        &child_process,
        "execFileSync",
        &["git".into(), arguments.into(), options],
    )?
    .as_string()
    .ok_or_else(|| HostError("git wrote no text".to_owned()))
}

trait Assign {
    fn tap_assign(self, source: &JsValue) -> JsValue;
}

impl Assign for JsValue {
    fn tap_assign(self, source: &JsValue) -> JsValue {
        if source.is_object() {
            js_sys::Object::assign(
                self.unchecked_ref::<js_sys::Object>(),
                source.unchecked_ref::<js_sys::Object>(),
            );
        }
        self
    }
}

/// The commit checked out in `directory`.
pub(crate) fn git_commit(directory: Option<&str>) -> Option<String> {
    git(directory, &["rev-parse", "HEAD"], None)
        .ok()
        .map(|commit| commit.trim().to_owned())
}

/// Checkpoints in the git notes of `refs/notes/checkpoints/<namespace>`.
pub(crate) struct GitStorage {
    pub(crate) namespace: String,
    pub(crate) root: Option<String>,
}

impl GitStorage {
    fn notes(&self, arguments: &[&str], input: Option<&str>) -> HostResult<String> {
        let reference = format!("--ref=refs/notes/checkpoints/{}", self.namespace);
        let mut all = vec!["notes", reference.as_str()];
        all.extend_from_slice(arguments);
        git(self.root.as_deref(), &all, input)
    }

    fn read(&self) -> Option<CheckpointData> {
        serde_json::from_str(&self.notes(&["show"], None).ok()?).ok()
    }
}

impl CheckpointStorage for GitStorage {
    fn kind(&self) -> &'static str {
        "git"
    }

    fn load(&self) -> LocalBoxFuture<'_, HostResult<Option<CheckpointData>>> {
        Box::pin(async move { Ok(self.read()) })
    }

    fn save<'a>(&'a self, data: &'a mut CheckpointData) -> LocalBoxFuture<'a, HostResult<()>> {
        Box::pin(async move {
            if git(self.root.as_deref(), &["rev-parse", "--git-dir"], None).is_err() {
                return Ok(());
            }
            data.updated_at = JsClock.timestamp();
            self.notes(&["add", "-f", "-F", "-"], Some(&data.to_file_text()))
                .map(drop)
        })
    }

    fn delete(&self) -> LocalBoxFuture<'_, HostResult<()>> {
        Box::pin(async move {
            let _ = self.notes(&["remove"], None);
            Ok(())
        })
    }

    fn exists(&self) -> LocalBoxFuture<'_, bool> {
        Box::pin(async move { self.read().is_some() })
    }
}

struct JsProvenance;

impl ProvenanceSource for JsProvenance {
    fn runtime(&self) -> IndexMap<String, String> {
        let Some(process) = js::process() else {
            return IndexMap::from([
                ("platform".to_owned(), "browser".to_owned()),
                ("arch".to_owned(), "wasm32".to_owned()),
            ]);
        };
        let text = |name: &str| js::get(&process, name).as_string().unwrap_or_default();
        IndexMap::from([
            ("platform".to_owned(), text("platform")),
            ("arch".to_owned(), text("arch")),
            ("nodeVersion".to_owned(), text("version")),
        ])
    }

    fn git_state(&self) -> GitState {
        let Some(commit) = git_commit(None) else {
            return GitState::default();
        };
        GitState {
            commit: Some(commit),
            dirty: git(None, &["status", "--porcelain"], None)
                .is_ok_and(|status| !status.is_empty()),
        }
    }
}

struct JsMemory(JsValue);

impl MemoryProbe for JsMemory {
    fn usage(&self) -> MemoryUsage {
        let usage = js::call(&self.0, "memoryUsage", &[]).unwrap_or(JsValue::UNDEFINED);
        let bytes = |name: &str| js::get(&usage, name).as_f64().unwrap_or(0.0);
        MemoryUsage {
            rss_bytes: bytes("rss"),
            heap_total_bytes: bytes("heapTotal"),
            heap_used_bytes: bytes("heapUsed"),
            external_bytes: bytes("external"),
            array_buffers_bytes: bytes("arrayBuffers"),
        }
    }
}

struct ConsoleLogger;

fn console(method: &str, message: &str) {
    if let Some(console) = js::global("console") {
        let _ = js::call(&console, method, &[message.into()]);
    }
}

impl Logger for ConsoleLogger {
    fn debug(&self, message: &str) {
        console("log", message);
    }

    fn info(&self, message: &str) {
        console("log", message);
    }

    fn warn(&self, message: &str) {
        console("warn", message);
    }
}

/// The platform of this runtime. A browser has no memory figures or git state.
pub(crate) fn platform() -> Platform {
    Platform {
        clock: Rc::new(JsClock),
        timer: Rc::new(JsTimer),
        provenance: Rc::new(JsProvenance),
        memory: js::process().map(|process| Rc::new(JsMemory(process)) as Rc<dyn MemoryProbe>),
        schemas: Some(Rc::new(JsonSchemaCompiler)),
        logger: Rc::new(ConsoleLogger),
        memory_limit_mb: js::process().and_then(|process| {
            js::get(&js::get(&process, "env"), "MEMORY_LIMIT_MB")
                .as_string()?
                .trim()
                .parse()
                .ok()
        }),
    }
}

/// The local filesystem through `node:fs`.
pub(crate) struct NodeFileSystem;

impl NodeFileSystem {
    fn run(method: &str, arguments: &[JsValue]) -> HostResult<JsValue> {
        js::call(&js::builtin("node:fs")?, method, arguments)
    }
}

impl FileSystem for NodeFileSystem {
    fn read_file<'a>(&'a self, path: &'a str) -> LocalBoxFuture<'a, HostResult<String>> {
        Box::pin(async move {
            Ok(Self::run("readFileSync", &[path.into(), "utf8".into()])?
                .as_string()
                .unwrap_or_default())
        })
    }

    fn write_file<'a>(
        &'a self,
        path: &'a str,
        content: &'a str,
    ) -> LocalBoxFuture<'a, HostResult<()>> {
        Box::pin(
            async move { Self::run("writeFileSync", &[path.into(), content.into()]).map(drop) },
        )
    }

    fn create_dir_all<'a>(&'a self, path: &'a str) -> LocalBoxFuture<'a, HostResult<()>> {
        Box::pin(async move {
            let options = js::object(&[("recursive", JsValue::TRUE)]);
            Self::run("mkdirSync", &[path.into(), options]).map(drop)
        })
    }

    fn remove_file<'a>(&'a self, path: &'a str) -> LocalBoxFuture<'a, HostResult<()>> {
        Box::pin(async move { Self::run("unlinkSync", &[path.into()]).map(drop) })
    }

    fn read_dir<'a>(&'a self, path: &'a str) -> LocalBoxFuture<'a, HostResult<Vec<String>>> {
        Box::pin(async move {
            let entries: Array = Self::run("readdirSync", &[path.into()])?.unchecked_into();
            Ok(entries
                .iter()
                .filter_map(|entry| entry.as_string())
                .collect())
        })
    }
}

/// Binary subjects run through `node:child_process`.
pub(crate) struct NodeProcessRunner;

impl ProcessRunner for NodeProcessRunner {
    fn run(
        &self,
        request: ProcessRequest,
    ) -> LocalBoxFuture<'static, Result<ProcessOutput, ProcessError>> {
        Box::pin(run_process(request))
    }
}

async fn run_process(request: ProcessRequest) -> Result<ProcessOutput, ProcessError> {
    let spawn_failed = |error: HostError| ProcessError::Spawn(error.0);
    let child_process = js::builtin("node:child_process").map_err(spawn_failed)?;
    let process = js::process().map_or(JsValue::UNDEFINED, |p| js::get(&p, "env"));
    let environment = js::object(&[]).tap_assign(&process);
    for (name, value) in &request.env {
        js::set(&environment, name, &value.as_str().into());
    }
    let options = js::object(&[("env", environment)]);
    if let Some(directory) = &request.cwd {
        js::set(&options, "cwd", &directory.as_str().into());
    }
    let arguments: Array = request.args.iter().map(|a| JsValue::from_str(a)).collect();
    let child = js::call(
        &child_process,
        "spawn",
        &[request.command.as_str().into(), arguments.into(), options],
    )
    .map_err(spawn_failed)?;

    let (done, closed) = oneshot::channel::<Result<Option<i32>, String>>();
    let done = Rc::new(RefCell::new(Some(done)));
    let finish = move |done: &Rc<RefCell<Option<oneshot::Sender<_>>>>, outcome| {
        if let Some(sender) = done.borrow_mut().take() {
            let _ = sender.send(outcome);
        }
    };
    let on_close = {
        let done = Rc::clone(&done);
        Closure::<dyn FnMut(JsValue)>::new(move |code: JsValue| {
            finish(&done, Ok(code.as_f64().map(|code| code as i32)));
        })
    };
    let on_error = {
        let done = Rc::clone(&done);
        Closure::<dyn FnMut(JsValue)>::new(move |error: JsValue| {
            finish(&done, Err(js::message(&error)));
        })
    };
    let collect = |stream: &str| {
        let text = Rc::new(RefCell::new(String::new()));
        let sink = Rc::clone(&text);
        let on_data = Closure::<dyn FnMut(JsValue)>::new(move |chunk: JsValue| {
            sink.borrow_mut()
                .push_str(&chunk.as_string().unwrap_or_default());
        });
        let stream = js::get(&child, stream);
        let _ = js::call(&stream, "setEncoding", &["utf8".into()]);
        let _ = js::call(&stream, "on", &["data".into(), on_data.as_ref().clone()]);
        (text, on_data)
    };
    let (stdout, _on_stdout) = collect("stdout");
    let (stderr, _on_stderr) = collect("stderr");
    js::call(&child, "on", &["close".into(), on_close.as_ref().clone()]).map_err(spawn_failed)?;
    js::call(&child, "on", &["error".into(), on_error.as_ref().clone()]).map_err(spawn_failed)?;
    let input = js::get(&child, "stdin");
    // A child that exits without reading its input breaks the pipe; its exit status says what happened.
    let ignore = Closure::<dyn FnMut(JsValue)>::new(|_: JsValue| {});
    let _ = js::call(&input, "on", &["error".into(), ignore.as_ref().clone()]);
    let _ = js::call(&input, "end", &[request.stdin.as_str().into()]);

    let timeout = Timeout::new(request.timeout_ms);
    let outcome = match futures::future::select(closed, timeout.fired()).await {
        futures::future::Either::Left((outcome, _)) => outcome,
        futures::future::Either::Right(_) => {
            let _ = js::call(&child, "kill", &["SIGKILL".into()]);
            for stream in ["stdin", "stdout", "stderr"] {
                let _ = js::call(&js::get(&child, stream), "destroy", &[]);
            }
            let _ = js::call(&child, "removeAllListeners", &[]);
            let _ = js::call(&child, "unref", &[]);
            return Err(ProcessError::Timeout);
        }
    };
    let exit_code = outcome
        .map_err(|_| ProcessError::Spawn("the process was lost".to_owned()))?
        .map_err(ProcessError::Spawn)?;
    Ok(ProcessOutput {
        stdout: stdout.take(),
        stderr: stderr.take(),
        exit_code,
    })
}
