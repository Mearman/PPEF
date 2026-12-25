//! Experiment execution: planning, running, checkpointing, sharding and binary subjects.
//!
//! The core never touches the environment directly. Clocks, timers, provenance, memory statistics, filesystems and process spawning are traits (see [`platform`], [`storage`] and [`binary`]); `std` implementations exist on every target except `wasm32`, where the bindings supply them.

pub mod binary;
pub mod checkpoint;
pub mod memory;
pub mod platform;
pub mod resources;
pub mod run_id;
mod runner;
pub mod shard;
pub mod storage;
#[cfg(not(target_arch = "wasm32"))]
pub mod threaded;

pub use runner::{
    Definitions, ExecutionProgress, ExecutionSummary, Executor, ExecutorConfig, ExecutorError,
    PlannedRun, RunError, RunObserver, SchemaCompiler, SchemaValidator,
};
