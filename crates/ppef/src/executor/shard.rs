//! Splitting a plan across isolated workers (Node worker threads, Python processes, native threads) and putting their answers back together.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::runner::{ExecutionSummary, PlannedRun, RunError};
use crate::types::EvaluationResult;

/// How long 2.x waited for its workers before giving up, in milliseconds. Bindings that run workers should apply it.
pub const WORKER_TIMEOUT_MS: u64 = 3_600_000;

/// The runs of one worker.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shard {
    pub index: usize,
    pub runs: Vec<PlannedRun>,
}

/// Contiguous groups of `ceil(runs / workers)` runs; there may be fewer groups than `workers`.
pub fn shard_runs(runs: &[PlannedRun], workers: usize) -> Vec<Shard> {
    let size = runs.len().div_ceil(workers.max(1)).max(1);
    runs.chunks(size)
        .enumerate()
        .map(|(index, runs)| Shard {
            index,
            runs: runs.to_vec(),
        })
        .collect()
}

/// The checkpoint file of worker `index` in `directory`.
pub fn shard_path(directory: &str, index: usize) -> String {
    format!(
        "{}/checkpoint-worker-{index:02}.json",
        directory.trim_end_matches('/')
    )
}

/// What a worker sends back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ShardResponse {
    /// The worker ran its shard.
    Done {
        results: Vec<EvaluationResult>,
        errors: Vec<RunError>,
    },
    /// The worker failed as a whole, so every run of its shard did.
    Error { error: String },
}

impl From<ExecutionSummary> for ShardResponse {
    fn from(summary: ExecutionSummary) -> Self {
        Self::Done {
            results: summary.results,
            errors: summary.errors,
        }
    }
}

/// Combine the responses of `shards`, given in the same order. Results are in shard order; a successful run is one without an error.
///
/// Call [`Executor::record_failures`](super::Executor::record_failures) on the summary to give the runs of a failed worker their records.
pub fn combine_shards(
    shards: &[Shard],
    responses: Vec<ShardResponse>,
    elapsed_ms: f64,
) -> ExecutionSummary {
    let mut summary = ExecutionSummary {
        elapsed_ms,
        ..ExecutionSummary::default()
    };
    for (shard, response) in shards.iter().zip(responses) {
        summary.total_runs += shard.runs.len();
        match response {
            ShardResponse::Done { results, errors } => {
                summary.results.extend(results);
                summary.errors.extend(errors);
            }
            ShardResponse::Error { error } => {
                summary.errors.extend(shard.runs.iter().map(|run| RunError {
                    run_id: run.run_id.clone(),
                    error: error.clone(),
                }));
            }
        }
    }
    summary.failed_runs = summary.errors.len();
    let failed: HashSet<&str> = summary
        .errors
        .iter()
        .map(|failure| failure.run_id.as_str())
        .collect();
    let succeeded = summary
        .results
        .iter()
        .filter(|result| !failed.contains(result.run.run_id.as_str()))
        .count();
    summary.successful_runs = succeeded;
    summary
}
