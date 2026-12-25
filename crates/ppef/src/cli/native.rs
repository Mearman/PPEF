//! The host of the native `ppef` binary: the local filesystem and processes, worker threads, and no language to load modules with.

use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

use futures::executor::block_on;
use futures::future::LocalBoxFuture;

use super::host::{CliHost, Console, ModuleLoader, ModuleRequest, ShardRunner, module_load_error};
use super::run::{WorkerJob, run_worker};
use crate::executor::binary::{NativeProcessRunner, ProcessRunner};
use crate::executor::platform::Platform;
use crate::executor::resources::{DEFAULT_RESOURCE_SHARE, calculate_resources_sync};
use crate::executor::shard::{Shard, ShardResponse};
use crate::executor::storage::{FileSystem, NativeFileSystem};
use crate::host::{CaseDefinition, HostResult, MetricsExtractor, SutDefinition};
use crate::types::SutRegistration;
use serde_json::Value;

/// Write a line to a standard stream. A reader that has gone away, as in `ppef plan | head -1`, is not a failure.
///
/// # Panics
/// On any other write error, as `println!` does.
fn write_line(stream: &mut dyn std::io::Write, message: &str) {
    if let Err(error) = writeln!(stream, "{message}") {
        assert!(
            error.kind() == std::io::ErrorKind::BrokenPipe,
            "failed printing: {error}"
        );
    }
}

/// Writes to the process's standard output and error.
#[derive(Debug, Clone, Copy, Default)]
pub struct StdConsole;

impl Console for StdConsole {
    fn out(&self, message: &str) {
        write_line(&mut std::io::stdout(), message);
    }

    fn err(&self, message: &str) {
        write_line(&mut std::io::stderr(), message);
    }
}

/// [`NativeFileSystem`] with the path named in read and write errors.
#[derive(Clone, Copy)]
struct NamingFileSystem;

fn naming<T>(outcome: HostResult<T>, path: &str) -> HostResult<T> {
    outcome.map_err(|error| crate::host::HostError(format!("{error}, open '{path}'")))
}

impl FileSystem for NamingFileSystem {
    fn read_file<'a>(&'a self, path: &'a str) -> LocalBoxFuture<'a, HostResult<String>> {
        Box::pin(async move { naming(NativeFileSystem.read_file(path).await, path) })
    }

    fn write_file<'a>(
        &'a self,
        path: &'a str,
        content: &'a str,
    ) -> LocalBoxFuture<'a, HostResult<()>> {
        Box::pin(async move { naming(NativeFileSystem.write_file(path, content).await, path) })
    }

    fn create_dir_all<'a>(&'a self, path: &'a str) -> LocalBoxFuture<'a, HostResult<()>> {
        NativeFileSystem.create_dir_all(path)
    }

    fn remove_file<'a>(&'a self, path: &'a str) -> LocalBoxFuture<'a, HostResult<()>> {
        NativeFileSystem.remove_file(path)
    }

    fn read_dir<'a>(&'a self, path: &'a str) -> LocalBoxFuture<'a, HostResult<Vec<String>>> {
        NativeFileSystem.read_dir(path)
    }
}

/// The host of the native binary. Its console and working directory can be replaced, which tests do.
#[derive(Clone)]
pub struct NativeHost<C: Console = StdConsole> {
    console: C,
    directory: PathBuf,
}

impl<C: Console> NativeHost<C> {
    /// A host that resolves relative paths against `directory`.
    ///
    /// The filesystem still resolves them against the process's working directory, so pass that directory, or only absolute paths to the command line.
    pub fn new(console: C, directory: impl Into<PathBuf>) -> Self {
        Self {
            console,
            directory: directory.into(),
        }
    }

    fn cannot_load<T>(request: &ModuleRequest) -> LocalBoxFuture<'static, HostResult<T>>
    where
        T: 'static,
    {
        let reason = if request.module.ends_with(".py") {
            "the native ppef binary cannot load Python modules; install the Python package (pip install ppef) and use its ppef command"
        } else {
            "the native ppef binary cannot load JavaScript modules; use the npm package (npm install ppef, then npx ppef)"
        };
        let error = module_load_error(&request.module, reason);
        Box::pin(async move { Err(error) })
    }
}

impl<C: Console> Console for NativeHost<C> {
    fn out(&self, message: &str) {
        self.console.out(message);
    }

    fn err(&self, message: &str) {
        self.console.err(message);
    }
}

impl<C: Console> ModuleLoader<Value> for NativeHost<C> {
    fn load_sut<'a>(
        &'a self,
        request: &'a ModuleRequest,
        _registration: &'a SutRegistration,
    ) -> LocalBoxFuture<'a, HostResult<Rc<dyn SutDefinition<Value>>>> {
        Self::cannot_load(request)
    }

    fn load_case<'a>(
        &'a self,
        request: &'a ModuleRequest,
    ) -> LocalBoxFuture<'a, HostResult<Rc<dyn CaseDefinition<Value>>>> {
        Self::cannot_load(request)
    }

    fn load_metrics<'a>(
        &'a self,
        request: &'a ModuleRequest,
    ) -> LocalBoxFuture<'a, HostResult<Rc<dyn MetricsExtractor<Value>>>> {
        Self::cannot_load(request)
    }
}

impl<C: Console> ShardRunner for NativeHost<C> {
    fn max_workers(&self) -> usize {
        calculate_resources_sync(DEFAULT_RESOURCE_SHARE).max_workers
    }

    fn run_shards<'a>(
        &'a self,
        job: &'a WorkerJob,
        shards: &'a [Shard],
    ) -> LocalBoxFuture<'a, HostResult<Vec<ShardResponse>>> {
        // Workers print nothing of their own, so each gets a silent copy of this host.
        struct Silent;
        impl Console for Silent {
            fn out(&self, _: &str) {}
            fn err(&self, _: &str) {}
        }
        let directory = &self.directory;
        let responses = std::thread::scope(|scope| {
            let workers: Vec<_> = shards
                .iter()
                .map(|shard| {
                    scope.spawn(move || {
                        let host = NativeHost::new(Silent, directory.clone());
                        block_on(run_worker::<Value>(&host, job, shard))
                    })
                })
                .collect();
            workers
                .into_iter()
                .map(|worker| {
                    worker.join().unwrap_or_else(|_| ShardResponse::Error {
                        error: "Worker thread panicked".to_owned(),
                    })
                })
                .collect()
        });
        Box::pin(async move { Ok(responses) })
    }
}

/// `path` without `.` and `..` components, which Node's `path.resolve` removes without consulting the filesystem.
fn normalise(path: &Path) -> String {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out.to_string_lossy().into_owned()
}

impl<C: Console> CliHost<Value> for NativeHost<C> {
    fn file_system(&self) -> Rc<dyn FileSystem> {
        Rc::new(NamingFileSystem)
    }

    fn platform(&self) -> Platform {
        Platform::native()
    }

    fn process_runner(&self) -> Rc<dyn ProcessRunner> {
        Rc::new(NativeProcessRunner)
    }

    fn resolve(&self, base: Option<&str>, path: &str) -> String {
        let mut full = self.directory.clone();
        full.extend(base);
        full.push(path);
        normalise(&full)
    }

    fn parent(&self, path: &str) -> String {
        match Path::new(path).parent().and_then(Path::to_str) {
            Some("") | None => ".".to_owned(),
            Some(parent) => parent.to_owned(),
        }
    }
}
