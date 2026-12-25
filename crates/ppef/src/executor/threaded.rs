//! Parallel execution on native threads, each with its own definitions.

use std::sync::mpsc;
use std::time::Instant;

use futures::executor::block_on;
use futures::future::LocalBoxFuture;

use super::platform::Platform;
use super::resources::{DEFAULT_RESOURCE_SHARE, calculate_resources_sync, worker_count};
use super::runner::{
    Definitions, ExecutionSummary, Executor, ExecutorConfig, ExecutorError, PlannedRun, RunError,
    RunObserver,
};
use super::shard::{Shard, ShardResponse, combine_shards, shard_runs};
use crate::host::{HostResult, HostValue};
use crate::types::EvaluationResult;

struct Forward(mpsc::Sender<EvaluationResult>);

impl RunObserver for Forward {
    fn on_result<'a>(&'a self, result: &'a EvaluationResult) -> LocalBoxFuture<'a, HostResult<()>> {
        // The receiver outlives every worker, so sending cannot fail while one is running.
        let _ = self.0.send(result.clone());
        Box::pin(async { Ok(()) })
    }
}

fn run_shard<V: HostValue>(
    config: ExecutorConfig,
    platform: Platform,
    definitions: HostResult<Definitions<V>>,
    shard: &Shard,
    observer: &Forward,
) -> ShardResponse {
    let outcome = definitions
        .map_err(ExecutorError::Run)
        .and_then(|definitions| {
            let executor = Executor::new(config, platform)?;
            block_on(executor.execute(&definitions, Some(&shard.runs), observer))
        });
    match outcome {
        Ok(summary) => summary.into(),
        Err(error) => ShardResponse::Error {
            error: error.to_string(),
        },
    }
}

/// A failed thread sends no summary, but the results it had already sent stand.
fn keep_received(
    shard: &Shard,
    response: ShardResponse,
    received: &[EvaluationResult],
) -> ShardResponse {
    let ShardResponse::Error { error } = response else {
        return response;
    };
    let mut results = Vec::new();
    let mut errors = Vec::new();
    for run in &shard.runs {
        match received
            .iter()
            .find(|result| result.run.run_id == run.run_id)
        {
            Some(result) => results.push(result.clone()),
            None => errors.push(RunError {
                run_id: run.run_id.clone(),
                error: error.clone(),
            }),
        }
    }
    ShardResponse::Done { results, errors }
}

/// Run `planned` (or the whole plan) on `threads` threads, by default 75% of the processors and never more than that.
///
/// `factory` builds the definitions once per thread, and once on the calling thread for planning; `platform` builds each thread's environment. `on_result` is called on the calling thread as results arrive.
/// A failure of a whole thread, including a failed run with `continue_on_error` off, is recorded against each run of its shard that had not produced a result.
/// An error of `on_result` is recorded against its run, which keeps its result.
///
/// # Errors
/// Returns the error of the factory or of the executor's construction.
pub fn run_threaded<V: HostValue>(
    config: &ExecutorConfig,
    factory: &(dyn Fn() -> HostResult<Definitions<V>> + Send + Sync),
    platform: &(dyn Fn() -> Platform + Sync),
    threads: Option<usize>,
    planned: Option<&[PlannedRun]>,
    mut on_result: impl FnMut(&EvaluationResult) -> HostResult<()>,
) -> Result<ExecutionSummary, ExecutorError> {
    let start = Instant::now();
    let definitions = factory().map_err(ExecutorError::Run)?;
    let executor = Executor::new(config.clone(), platform())?;
    let all;
    let planned = match planned {
        Some(planned) => planned,
        None => {
            all = executor.plan(&definitions.suts, &definitions.cases);
            &all
        }
    };
    let max_workers = calculate_resources_sync(DEFAULT_RESOURCE_SHARE).max_workers;
    let shards = shard_runs(
        planned,
        worker_count(threads.or(config.concurrency), max_workers),
    );
    let worker_config = ExecutorConfig {
        concurrency: None,
        ..config.clone()
    };
    let mut received: Vec<EvaluationResult> = Vec::new();
    let mut observer_errors = Vec::new();
    let responses = std::thread::scope(|scope| {
        let (sender, receiver) = mpsc::channel();
        let workers: Vec<_> = shards
            .iter()
            .map(|shard| {
                let observer = Forward(sender.clone());
                let config = worker_config.clone();
                scope.spawn(move || run_shard(config, platform(), factory(), shard, &observer))
            })
            .collect();
        drop(sender);
        for result in receiver {
            if let Err(error) = on_result(&result) {
                observer_errors.push(RunError {
                    run_id: result.run.run_id.clone(),
                    error: error.0,
                });
            }
            received.push(result);
        }
        workers
            .into_iter()
            .map(|worker| {
                worker.join().unwrap_or_else(|_| ShardResponse::Error {
                    error: "Worker thread panicked".to_owned(),
                })
            })
            .collect::<Vec<_>>()
    });
    let responses = shards
        .iter()
        .zip(responses)
        .map(|(shard, response)| keep_received(shard, response, &received))
        .collect();
    let mut summary = combine_shards(&shards, responses, start.elapsed().as_secs_f64() * 1000.0);
    for failure in observer_errors {
        if summary
            .results
            .iter()
            .any(|result| result.run.run_id == failure.run_id)
        {
            summary.successful_runs -= 1;
        }
        summary.failed_runs += 1;
        summary.errors.push(failure);
    }
    executor.record_failures(&mut summary, planned, &definitions.suts, &definitions.cases);
    Ok(summary)
}
