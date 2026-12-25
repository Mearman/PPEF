//! Subjects that are external programs, fed on standard input and read from standard output.

use std::marker::PhantomData;
use std::rc::Rc;

use futures::future::LocalBoxFuture;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::host::{HostError, HostResult, HostValue, Sut, SutDefinition};
use crate::types::SutRegistration;

const DEFAULT_TIMEOUT_MS: u64 = 30_000;

/// How values are written to and read from a program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub enum IoFormat {
    Json,
    Raw,
    Lines,
}

/// How to run a program as a subject.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct BinarySutConfig {
    pub command: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// By default the current directory.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// Added to the environment of the host process.
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub env: crate::json::Texts,
    /// By default JSON.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_format: Option<IoFormat>,
    /// Unset, output that parses as JSON is JSON and other output is text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_format: Option<IoFormat>,
    /// Milliseconds per run; 0 means no limit, unset 30000.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u64>,
    /// Unset, 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub success_exit_code: Option<i32>,
}

/// A process to run.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessRequest {
    pub command: String,
    pub args: Vec<String>,
    pub cwd: Option<String>,
    /// Added to the inherited environment.
    pub env: IndexMap<String, String>,
    /// Written to standard input, which is then closed. A program that does not read it is not an error.
    pub stdin: String,
    /// 0 means no limit.
    pub timeout_ms: u64,
}

/// A finished process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessOutput {
    pub stdout: String,
    pub stderr: String,
    /// `None` when a signal ended the process.
    pub exit_code: Option<i32>,
}

/// Why a process has no output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProcessError {
    /// It outlived its limit and was killed.
    Timeout,
    /// It could not be started.
    Spawn(String),
}

/// Runs processes. The future must stay pending while the process runs, so that timeouts and concurrency work.
pub trait ProcessRunner {
    /// Run `request` to completion.
    fn run(
        &self,
        request: ProcessRequest,
    ) -> LocalBoxFuture<'static, Result<ProcessOutput, ProcessError>>;
}

/// ECMAScript `String(value)` of a JSON value.
fn js_string(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number
            .as_f64()
            .map_or_else(|| "null".to_owned(), crate::json::format_number),
        Value::String(text) => text.clone(),
        Value::Array(items) => join(items, ","),
        Value::Object(_) => "[object Object]".to_owned(),
    }
}

/// ECMAScript `Array.prototype.join`, in which null elements are empty.
fn join(items: &[Value], separator: &str) -> String {
    items
        .iter()
        .map(|item| {
            if item.is_null() {
                String::new()
            } else {
                js_string(item)
            }
        })
        .collect::<Vec<_>>()
        .join(separator)
}

/// The standard input for `inputs`. Only the `lines` format ends with a newline.
pub fn serialize_input(format: IoFormat, inputs: &Value) -> String {
    match format {
        IoFormat::Json => crate::json::to_string(inputs).expect("a JSON value always serialises"),
        IoFormat::Raw => js_string(inputs),
        IoFormat::Lines => {
            let text = match inputs {
                Value::Array(items) => join(items, "\n"),
                other => js_string(other),
            };
            text + "\n"
        }
    }
}

/// The value of a program's standard output; `null` when it is blank.
///
/// # Errors
/// Returns the parser's message when the format is JSON and the output is not.
pub fn deserialize_output(format: Option<IoFormat>, stdout: &str) -> HostResult<Value> {
    // ECMAScript `trim` also removes the byte order mark.
    let text =
        stdout.trim_matches(|character: char| character.is_whitespace() || character == '\u{feff}');
    if text.is_empty() {
        return Ok(Value::Null);
    }
    match format {
        Some(IoFormat::Json) => {
            serde_json::from_str(text).map_err(|error| HostError(error.to_string()))
        }
        Some(IoFormat::Raw) => Ok(Value::from(text)),
        Some(IoFormat::Lines) => Ok(text
            .split('\n')
            .filter(|line| !line.is_empty())
            .map(Value::from)
            .collect()),
        None => Ok(serde_json::from_str(text).unwrap_or_else(|_| Value::from(text))),
    }
}

/// A program as a subject.
#[derive(Clone)]
pub struct BinarySut {
    id: String,
    config: BinarySutConfig,
    runner: Rc<dyn ProcessRunner>,
}

impl BinarySut {
    /// A subject with the unset input format, timeout and success code filled in.
    pub fn new(
        id: impl Into<String>,
        config: BinarySutConfig,
        runner: Rc<dyn ProcessRunner>,
    ) -> Self {
        let config = BinarySutConfig {
            input_format: Some(config.input_format.unwrap_or(IoFormat::Json)),
            timeout: Some(config.timeout.unwrap_or(DEFAULT_TIMEOUT_MS)),
            success_exit_code: Some(config.success_exit_code.unwrap_or(0)),
            ..config
        };
        Self {
            id: id.into(),
            config,
            runner,
        }
    }

    /// The subject's identifier.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The configuration in force.
    pub fn config(&self) -> &BinarySutConfig {
        &self.config
    }

    /// Run the program on `inputs`.
    ///
    /// # Errors
    /// Returns a message for a timeout, a failure to start, an unexpected exit code or unparsable output.
    pub async fn invoke(&self, inputs: &Value) -> HostResult<Value> {
        let config = &self.config;
        let timeout_ms = config.timeout.unwrap_or(DEFAULT_TIMEOUT_MS);
        let request = ProcessRequest {
            command: config.command.clone(),
            args: config.args.clone(),
            cwd: config.cwd.clone(),
            env: config.env.clone(),
            stdin: serialize_input(config.input_format.unwrap_or(IoFormat::Json), inputs),
            timeout_ms,
        };
        let output = self.runner.run(request).await.map_err(|error| {
            HostError(match error {
                ProcessError::Timeout => format!("BinarySut timeout after {timeout_ms}ms"),
                ProcessError::Spawn(reason) => format!("BinarySut failed to spawn: {reason}"),
            })
        })?;
        if output.exit_code != Some(config.success_exit_code.unwrap_or(0)) {
            let code = output
                .exit_code
                .map_or_else(|| "null".to_owned(), |code| code.to_string());
            return Err(HostError(format!(
                "BinarySut exited with code {code}: {}",
                output.stderr
            )));
        }
        deserialize_output(config.output_format, &output.stdout)
    }
}

impl<V: HostValue> Sut<V> for BinarySut {
    fn run(&self, inputs: V) -> LocalBoxFuture<'_, HostResult<V>> {
        Box::pin(async move {
            let inputs = inputs.to_json().unwrap_or(Value::Null);
            Ok(V::from_json(&self.invoke(&inputs).await?))
        })
    }
}

/// Options of a [`BinarySutDefinition`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CreateBinarySutOptions {
    /// Unset, `binary-<command>`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(flatten)]
    pub config: BinarySutConfig,
}

/// The registration and factory of a program subject.
pub struct BinarySutDefinition<V: HostValue> {
    registration: SutRegistration,
    options: CreateBinarySutOptions,
    runner: Rc<dyn ProcessRunner>,
    value: PhantomData<V>,
}

impl<V: HostValue> BinarySutDefinition<V> {
    /// A definition that runs `options` through `runner`.
    pub fn new(
        registration: SutRegistration,
        options: CreateBinarySutOptions,
        runner: Rc<dyn ProcessRunner>,
    ) -> Self {
        Self {
            registration,
            options,
            runner,
            value: PhantomData,
        }
    }

    /// An instance whose settings are the options with `overrides` applied over them; an `id` among the overrides names it.
    ///
    /// # Errors
    /// Returns why the overridden settings are not a valid configuration.
    pub fn instantiate(&self, overrides: Option<&Map<String, Value>>) -> HostResult<BinarySut> {
        let invalid = |error: serde_json::Error| HostError(error.to_string());
        let mut settings = serde_json::to_value(&self.options.config).map_err(invalid)?;
        let id = overrides
            .and_then(|overrides| overrides.get("id"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| self.options.id.clone())
            .unwrap_or_else(|| format!("binary-{}", self.options.config.command));
        if let (Some(settings), Some(overrides)) = (settings.as_object_mut(), overrides) {
            settings.extend(overrides.clone());
        }
        let config = serde_json::from_value(settings).map_err(invalid)?;
        Ok(BinarySut::new(id, config, Rc::clone(&self.runner)))
    }
}

impl<V: HostValue> SutDefinition<V> for BinarySutDefinition<V> {
    fn registration(&self) -> &SutRegistration {
        &self.registration
    }

    fn create(&self, config: Option<&Map<String, Value>>) -> HostResult<Box<dyn Sut<V>>> {
        Ok(Box::new(self.instantiate(config)?))
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::NativeProcessRunner;

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::io::{ErrorKind, Read, Write};
    use std::process::{Child, Command, ExitStatus, Stdio};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use futures::channel::oneshot;
    use futures::future::LocalBoxFuture;

    use super::{ProcessError, ProcessOutput, ProcessRequest, ProcessRunner};

    /// How often an exit is looked for once a program with a time limit has closed its output.
    const EXIT_POLL: Duration = Duration::from_millis(1);

    /// Runs processes with `std`, each supervised by its own thread.
    #[derive(Debug, Clone, Copy, Default)]
    pub struct NativeProcessRunner;

    impl ProcessRunner for NativeProcessRunner {
        fn run(
            &self,
            request: ProcessRequest,
        ) -> LocalBoxFuture<'static, Result<ProcessOutput, ProcessError>> {
            let (send, receive) = oneshot::channel();
            std::thread::spawn(move || {
                // Nobody waits for the outcome when the run was abandoned.
                let _ = send.send(run_blocking(request));
            });
            Box::pin(async move {
                receive.await.unwrap_or_else(|_| {
                    Err(ProcessError::Spawn("supervising thread failed".to_owned()))
                })
            })
        }
    }

    fn drain(mut pipe: impl Read + Send + 'static) -> mpsc::Receiver<Vec<u8>> {
        let (send, receive) = mpsc::channel();
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            // A read error ends the stream; what arrived before it is kept.
            let _ = pipe.read_to_end(&mut bytes);
            let _ = send.send(bytes);
        });
        receive
    }

    fn collect(stream: &mpsc::Receiver<Vec<u8>>, deadline: Option<Instant>) -> Option<String> {
        let bytes = match deadline {
            Some(deadline) => stream
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .ok()?,
            None => stream.recv().ok()?,
        };
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    fn wait(child: &mut Child, deadline: Option<Instant>) -> Option<ExitStatus> {
        let Some(deadline) = deadline else {
            return child.wait().ok();
        };
        loop {
            if let Some(status) = child.try_wait().ok()? {
                return Some(status);
            }
            if Instant::now() >= deadline {
                return None;
            }
            std::thread::sleep(EXIT_POLL);
        }
    }

    fn run_blocking(request: ProcessRequest) -> Result<ProcessOutput, ProcessError> {
        let mut command = Command::new(&request.command);
        command
            .args(&request.args)
            .envs(&request.env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(cwd) = &request.cwd {
            command.current_dir(cwd);
        }
        let mut child = command.spawn().map_err(|error| {
            // Worded as Node words it, which is what 2.x recorded.
            ProcessError::Spawn(match error.kind() {
                ErrorKind::NotFound => format!("spawn {} ENOENT", request.command),
                ErrorKind::PermissionDenied => format!("spawn {} EACCES", request.command),
                _ => error.to_string(),
            })
        })?;
        let deadline = (request.timeout_ms > 0)
            .then(|| Instant::now() + Duration::from_millis(request.timeout_ms));
        let (Some(mut stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            return Err(ProcessError::Spawn("pipes were not created".to_owned()));
        };
        let input = request.stdin;
        std::thread::spawn(move || {
            // A program may exit without reading its input.
            let _ = stdin.write_all(input.as_bytes());
        });
        let (stdout, stderr) = (drain(stdout), drain(stderr));
        let finished = collect(&stdout, deadline).and_then(|out| {
            let err = collect(&stderr, deadline)?;
            let status = wait(&mut child, deadline)?;
            Some(ProcessOutput {
                stdout: out,
                stderr: err,
                exit_code: status.code(),
            })
        });
        finished.ok_or_else(|| {
            // Failure to kill means it has already exited.
            let _ = child.kill();
            let _ = child.wait();
            ProcessError::Timeout
        })
    }
}
