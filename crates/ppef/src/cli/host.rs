//! What the command line needs from a front end.

use std::rc::Rc;

use futures::future::LocalBoxFuture;

use super::run::WorkerJob;
use crate::executor::binary::ProcessRunner;
use crate::executor::platform::Platform;
use crate::executor::shard::{Shard, ShardResponse};
use crate::executor::storage::FileSystem;
use crate::host::{
    CaseDefinition, HostError, HostResult, HostValue, MetricsExtractor, SutDefinition,
};
use crate::types::SutRegistration;

/// Where the command line writes. Each call is one message without its final newline; a message may itself hold several lines.
pub trait Console {
    /// Write to standard output.
    fn out(&self, message: &str);
    /// Write to standard error.
    fn err(&self, message: &str);
}

/// An export of a host-language module, as an experiment configuration names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleRequest {
    /// The path as written in the configuration, for messages.
    pub module: String,
    /// The module's path resolved against the directory of the configuration file.
    pub path: String,
    pub export_name: String,
    /// The directory of the configuration file.
    pub base_dir: String,
}

/// Loads host-language definitions. It is not asked for `.json` modules or binary subjects, which the library handles.
///
/// Every error is printed as it is; use [`module_load_error`] for a module that cannot be imported so that all front ends word it alike.
pub trait ModuleLoader<V: HostValue> {
    /// A subject factory. The export is a function of a configuration object returning `{ id, config, run }`.
    ///
    /// The definition must report `registration`, and `create(overrides)` must call the factory with `registration.config` overlaid with `overrides`.
    ///
    /// # Errors
    /// When the module cannot be imported or the export is not a function.
    fn load_sut<'a>(
        &'a self,
        request: &'a ModuleRequest,
        registration: &'a SutRegistration,
    ) -> LocalBoxFuture<'a, HostResult<Rc<dyn SutDefinition<V>>>>;

    /// A case definition: the export is a function returning `{ case, getInput, getInputs }`.
    ///
    /// # Errors
    /// When the module cannot be imported, the export is not a function, or its value lacks `case.caseId`, `getInput` or `getInputs`.
    fn load_case<'a>(
        &'a self,
        request: &'a ModuleRequest,
    ) -> LocalBoxFuture<'a, HostResult<Rc<dyn CaseDefinition<V>>>>;

    /// A metrics extractor: the export is a function from a subject's result to named numbers.
    ///
    /// # Errors
    /// When the module cannot be imported or the export is not a function.
    fn load_metrics<'a>(
        &'a self,
        request: &'a ModuleRequest,
    ) -> LocalBoxFuture<'a, HostResult<Rc<dyn MetricsExtractor<V>>>>;
}

/// Runs shards of a plan in isolation from the command line's own process or instance.
pub trait ShardRunner {
    /// How many workers [`ShardRunner::run_shards`] may be given; 2.x used 75% of the processors.
    fn max_workers(&self) -> usize;

    /// Run every shard at once, each in its own worker that calls [`run_worker`](super::run_worker) with `job` and the shard, and return one response per shard in the same order.
    ///
    /// A worker that dies, or runs longer than [`WORKER_TIMEOUT_MS`](crate::executor::shard::WORKER_TIMEOUT_MS), answers [`ShardResponse::Error`].
    ///
    /// # Errors
    /// Only when no worker could be started.
    fn run_shards<'a>(
        &'a self,
        job: &'a WorkerJob,
        shards: &'a [Shard],
    ) -> LocalBoxFuture<'a, HostResult<Vec<ShardResponse>>>;
}

/// The environment of [`run_cli`](super::run_cli).
pub trait CliHost<V: HostValue>: Console + ModuleLoader<V> + ShardRunner {
    /// The filesystem; relative paths are relative to the working directory. A read error's message should name the path.
    fn file_system(&self) -> Rc<dyn FileSystem>;

    /// Clocks, timers, provenance and memory figures. The command line supplies the schema compiler itself.
    fn platform(&self) -> Platform;

    /// Runs binary subjects.
    fn process_runner(&self) -> Rc<dyn ProcessRunner>;

    /// The absolute, normalised form of `path`, taken relative to `base`, or to the working directory without one, like Node's `path.resolve`.
    fn resolve(&self, base: Option<&str>, path: &str) -> String;

    /// The directory holding `path`, like Node's `path.dirname`.
    fn parent(&self, path: &str) -> String;
}

/// The error for a module that cannot be imported.
pub fn module_load_error(module: &str, reason: &str) -> HostError {
    HostError(format!("Failed to load module from {module}: {reason}"))
}
