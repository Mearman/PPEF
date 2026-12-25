//! The `ppef` command line, shared by the native binary and the npm and Python front ends.
//!
//! [`run_cli`] parses the arguments and carries out one command. Everything it needs from its environment comes through [`CliHost`], so the front ends differ only in how they load modules, reach the filesystem and run workers. Nothing here exits the process.
//!
//! # Data-only definitions
//!
//! A case or metrics-extractor `module` whose path ends in `.json` is read by the library itself, in every front end. `exportName` names a top-level key of the file.
//!
//! - A case is `{"case": {"caseId": "...", "caseClass": "...", "inputs": {...}}, "input": ..., "inputs": ...}`. `case` is an evaluation case; `input` is the resource handed to the subject as `inputs.input` (default `null`); `inputs` are the algorithm inputs (default `case.inputs`).
//! - A metrics extractor is `{"<metric name>": "<JSON Pointer>"}`, each pointer (RFC 6901) locating a number in the subject's result. A missing or non-numeric target fails the run.
//!
//! A subject cannot be data: use a binary subject (`"type": "binary"`).

mod args;
mod commands;
mod config;
mod data;
mod definitions;
mod host;
#[cfg(not(target_arch = "wasm32"))]
mod native;
mod run;

pub use config::{
    CaseConfig, ExperimentConfig, ExperimentMeta, LoadedConfig, MetricsExtractorConfig, SutConfig,
    SutConfigRegistration, SutKind, load_config, validate_config,
};
pub use host::{CliHost, Console, ModuleLoader, ModuleRequest, ShardRunner, module_load_error};
#[cfg(not(target_arch = "wasm32"))]
pub use native::{NativeHost, StdConsole};
pub use run::{ResultFile, WorkerJob, load_definitions, run_worker, worker_job};

pub(crate) use config::experiment_schema;

use crate::host::HostValue;

/// Carry out the command line `args` (without the program name) and return the exit status: 0 for success, 1 for any failure.
///
/// Relative paths are resolved by [`CliHost::resolve`] and by the host filesystem against the process's working directory. All output goes to the host's [`Console`]; files are written through its filesystem.
pub async fn run_cli<V: HostValue>(args: &[String], host: &dyn CliHost<V>) -> u8 {
    match args::parse(args) {
        args::Parsed::Print(text) => {
            host.out(&text);
            0
        }
        args::Parsed::Fail(message) => {
            host.err(&message);
            1
        }
        args::Parsed::Command(command) => commands::dispatch(command, host).await,
    }
}
