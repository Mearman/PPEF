//! The `run` command and the worker side of it.

use std::rc::Rc;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::args::RunOptions;
use super::commands::{Level, Log, describe_aggregate_brief, write_file, write_json};
use super::config::{
    CaseConfig, LoadedConfig, MetricsExtractorConfig, SutConfig, integral, load_config,
};
use super::definitions;
use super::host::CliHost;
use crate::aggregation::{
    AggregationPipelineOptions, aggregate_results, create_aggregation_output,
};
use crate::evaluators::{EvaluatorInput, PreparedEvaluator, prepare_evaluator};
use crate::executor::checkpoint::CheckpointData;
use crate::executor::platform::{Clock, Platform};
use crate::executor::resources::worker_count;
use crate::executor::shard::{Shard, ShardResponse, combine_shards, shard_runs};
use crate::executor::storage::{CheckpointStorage, FileStorage, find_shards};
use crate::executor::{Definitions, ExecutionSummary, Executor, ExecutorConfig};
use crate::host::{HostError, HostResult, HostValue};
use crate::schemas::JsonSchemaCompiler;
use crate::types::EvaluationResult;

/// Everything a worker needs to rebuild the definitions and run a shard. It serialises to JSON, so it can cross a thread or process boundary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerJob {
    pub executor: ExecutorConfig,
    pub base_dir: String,
    pub suts: Vec<SutConfig>,
    pub cases: Vec<CaseConfig>,
    pub metrics_extractor: MetricsExtractorConfig,
}

/// The content of a results file.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct ResultFile<'a> {
    pub version: &'a str,
    /// When the file was written.
    pub timestamp: String,
    pub count: usize,
    pub results: &'a [EvaluationResult],
}

/// What a loaded configuration asks to be run: its executor settings with the top-level and per-definition schemas, and `jobs` in place of `executor.concurrency` when given.
///
/// # Errors
/// When the `executor` object cannot be read.
pub fn worker_job(loaded: &LoadedConfig, jobs: Option<i64>) -> HostResult<WorkerJob> {
    let (config, raw) = (&loaded.config, &loaded.raw);
    let mut settings = raw
        .get("executor")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if let Some(jobs) = jobs {
        settings.insert("concurrency".to_owned(), Value::from(jobs.max(1)));
    }
    for (from, to) in [("input", "inputSchema"), ("output", "outputSchema")] {
        if let Some(schema) = raw.get("schemas").and_then(|schemas| schemas.get(from)) {
            settings.insert(to.to_owned(), schema.clone());
        }
    }
    let mut settings = executor_config(settings)?;
    settings.sut_output_schemas = config
        .suts
        .iter()
        .filter_map(|sut| Some((sut.id.clone(), sut.output_schema.clone()?)))
        .collect();
    settings.case_input_schemas = config
        .cases
        .iter()
        .filter_map(|case| Some((case.id.clone(), case.input_schema.clone()?)))
        .collect();
    Ok(WorkerJob {
        executor: settings,
        base_dir: loaded.base_dir.clone(),
        suts: config.suts.clone(),
        cases: config.cases.clone(),
        metrics_extractor: config.metrics_extractor.clone(),
    })
}

/// The platform of the host with the command line's schema compiler.
fn platform<V: HostValue>(host: &dyn CliHost<V>) -> Platform {
    Platform {
        schemas: Some(Rc::new(JsonSchemaCompiler)),
        ..host.platform()
    }
}

/// The `executor` object of a configuration, as the executor reads it.
pub(super) fn executor_config(object: Map<String, Value>) -> HostResult<ExecutorConfig> {
    ExecutorConfig::deserialize(integral(&Value::Object(object)))
        .map_err(|error| HostError(error.to_string()))
}

/// The subjects, cases and metrics extractor a job names, with `.json` definitions and binary subjects built here and the rest loaded through `host`.
///
/// # Errors
/// The first definition that cannot be read or loaded.
pub async fn load_definitions<V: HostValue>(
    host: &dyn CliHost<V>,
    job: &WorkerJob,
) -> HostResult<Definitions<V>> {
    Ok(Definitions {
        suts: definitions::suts(host, &job.base_dir, &job.suts).await?,
        cases: definitions::cases(host, &job.base_dir, &job.cases).await?,
        metrics: definitions::metrics(host, &job.base_dir, &job.metrics_extractor).await?,
    })
}

/// The worker side of [`ShardRunner::run_shards`](super::ShardRunner::run_shards): load the job's definitions through `host` and run the shard.
pub async fn run_worker<V: HostValue>(
    host: &dyn CliHost<V>,
    job: &WorkerJob,
    shard: &Shard,
) -> ShardResponse {
    let outcome = async {
        let definitions = load_definitions(host, job).await?;
        let config = ExecutorConfig {
            concurrency: None,
            ..job.executor.clone()
        };
        let executor =
            Executor::new(config, platform(host)).map_err(|error| HostError(error.to_string()))?;
        executor
            .execute(&definitions, Some(&shard.runs), &())
            .await
            .map_err(|error| HostError(error.to_string()))
    };
    match outcome.await {
        Ok(summary) => summary.into(),
        Err(error) => ShardResponse::Error { error: error.0 },
    }
}

/// Fold the checkpoint files left by workers in `<base_dir>/results/execute` into `checkpoint.json`.
async fn merge_checkpoint_shards<V: HostValue>(
    host: &dyn CliHost<V>,
    base_dir: &str,
    platform: &Platform,
    log: &Log<'_>,
) -> HostResult<()> {
    let files = host.file_system();
    let directory = host.resolve(Some(base_dir), "results/execute");
    let shards = find_shards(files.as_ref(), &directory).await;
    if shards.is_empty() {
        return Ok(());
    }
    log.info(&format!("Merging {} checkpoint shards...", shards.len()));
    let now = platform.clock.timestamp();
    let mut merged = CheckpointData {
        config_hash: "merged".to_owned(),
        created_at: now.clone(),
        updated_at: now,
        completed_run_ids: Vec::new(),
        results: IndexMap::new(),
        total_planned: 0,
        git_commit: None,
        worker_index: None,
        total_workers: None,
    };
    let storage = |path: &str| {
        FileStorage::new(
            path,
            Rc::clone(&files),
            Rc::clone(&platform.clock),
            Rc::clone(&platform.logger),
        )
    };
    for shard in &shards {
        let Some(data) = storage(shard).load().await? else {
            continue;
        };
        for run_id in data.completed_run_ids {
            if !merged.completed_run_ids.contains(&run_id) {
                merged.completed_run_ids.push(run_id);
            }
        }
        merged.results.extend(data.results);
        if merged.total_planned == 0 {
            merged.total_planned = data.total_planned;
        }
    }
    storage(&host.resolve(Some(&directory), "checkpoint.json"))
        .save(&mut merged)
        .await?;
    log.info("Checkpoint shards merged successfully");
    for shard in &shards {
        // The merged file already holds the shard, so one that cannot be removed loses nothing.
        let _ = files.remove_file(shard).await;
    }
    log.debug(&format!("Cleaned up {} shard files", shards.len()));
    Ok(())
}

/// `<experiment>-<kind>-<time to the second>.json`, safe as a file name.
fn output_filename(experiment: &str, kind: &str, clock: &dyn Clock) -> String {
    let timestamp = clock.timestamp().replace([':', '.'], "-");
    let timestamp = &timestamp[..timestamp.len() - "-000Z".len()];
    let mut name = String::new();
    let mut separated = false;
    for character in experiment.chars() {
        if character.is_ascii_alphanumeric() {
            name.push(character.to_ascii_lowercase());
            separated = false;
        } else if !separated {
            name.push('-');
            separated = true;
        }
    }
    format!("{name}-{kind}-{timestamp}.json")
}

pub(super) async fn run<V: HostValue>(host: &dyn CliHost<V>, options: &RunOptions) -> u8 {
    let level = if options.verbose {
        Level::Debug
    } else if options.quiet {
        Level::Silent
    } else {
        Level::Info
    };
    let log = Log::new(host, level);
    match carry_out(host, options, &log).await {
        Ok(()) => 0,
        Err(error) => {
            log.error(&error.0);
            1
        }
    }
}

async fn carry_out<V: HostValue>(
    host: &dyn CliHost<V>,
    options: &RunOptions,
    log: &Log<'_>,
) -> HostResult<()> {
    let failed = |error: crate::executor::ExecutorError| HostError(error.to_string());
    log.header(&format!(
        "Experiment: {}",
        if options.dry_run {
            "Dry Run"
        } else {
            "Execution"
        }
    ));
    let loaded = load_config(host, &options.config).await?;
    let (config, raw, base_dir) = (&loaded.config, &loaded.raw, &loaded.base_dir);
    log.info(&format!("Configuration: {}", loaded.config_path));
    log.info(&format!("Experiment: {}", config.experiment.name));
    if let Some(description) = config
        .experiment
        .description
        .as_ref()
        .filter(|d| !d.is_empty())
    {
        log.info(&format!("Description: {description}"));
    }

    // The declared claims and criteria are validated before anything runs, so that they are fixed in advance of their data.
    let evaluators = raw
        .get("evaluators")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|entry| {
            let kind = entry
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let settings = entry.get("config").cloned().unwrap_or(Value::Null);
            let prepared =
                prepare_evaluator(kind, &settings).map_err(|error| HostError(error.to_string()))?;
            Ok((kind.to_owned(), prepared))
        })
        .collect::<HostResult<Vec<(String, PreparedEvaluator)>>>()?;
    for (_, prepared) in &evaluators {
        for warning in &prepared.warnings {
            log.warn(warning);
        }
    }

    if let Some(jobs) = options.jobs {
        log.debug(&format!("Concurrency overridden to {jobs}"));
    }
    if options.unsafe_in_process {
        log.warn("Running in-process without worker thread isolation (SUT crashes can crash CLI)");
    }
    let job = worker_job(&loaded, options.jobs)?;

    log.subheader("Loading SUTs...");
    for sut in &config.suts {
        log.debug(&format!("Loading SUT: {} from {}", sut.id, sut.module));
    }
    let suts = definitions::suts(host, base_dir, &config.suts).await?;
    log.info(&format!("Loaded {} SUTs", suts.len()));
    log.subheader("Loading cases...");
    for case in &config.cases {
        log.debug(&format!("Loading case: {} from {}", case.id, case.module));
    }
    let cases = definitions::cases(host, base_dir, &config.cases).await?;
    log.info(&format!("Loaded {} cases", cases.len()));
    log.subheader("Loading metrics extractor...");
    let metrics = definitions::metrics(host, base_dir, &config.metrics_extractor).await?;
    log.info(&format!(
        "Metrics extractor loaded from {}",
        config.metrics_extractor.module
    ));

    let platform = platform(host);
    let executor = Executor::<V>::new(job.executor.clone(), platform.clone()).map_err(failed)?;
    log.subheader("Planning execution...");
    let planned = executor.plan(&suts, &cases);
    log.info(&format!("Planned {} runs", planned.len()));
    if options.dry_run {
        log.info("");
        log.subheader("Dry run - not executing");
        let ids: Vec<&str> = suts.iter().map(|s| s.registration().id.as_str()).collect();
        log.info(&format!("SUTs: {}", ids.join(", ")));
        let ids: Vec<&str> = cases.iter().map(|c| c.case().case_id.as_str()).collect();
        log.info(&format!("Cases: {}", ids.join(", ")));
        log.info(&format!("Total runs: {}", planned.len()));
        return Ok(());
    }

    log.subheader("Executing...");
    let start = platform.clock.monotonic_ms();
    let summary: ExecutionSummary = if options.unsafe_in_process {
        let definitions = Definitions {
            suts,
            cases,
            metrics,
        };
        executor
            .execute(&definitions, Some(&planned), &())
            .await
            .map_err(failed)?
    } else {
        let workers = worker_count(job.executor.concurrency, host.max_workers());
        let shards = shard_runs(&planned, workers);
        let responses = host.run_shards(&job, &shards).await?;
        let mut summary = combine_shards(&shards, responses, platform.clock.monotonic_ms() - start);
        executor.record_failures(&mut summary, &planned, &suts, &cases);
        summary
    };
    let elapsed = platform.clock.monotonic_ms() - start;
    log.info("");
    if !options.unsafe_in_process {
        // As in 2.x, a merge that fails does not discard the results in hand.
        if let Err(error) = merge_checkpoint_shards(host, base_dir, &platform, log).await {
            log.debug(&format!("Checkpoint merge skipped: {error}"));
        }
    }

    log.subheader("Execution Summary");
    log.info(&format!("Total runs: {}", summary.total_runs));
    log.info(&format!("Successful: {}", summary.successful_runs));
    log.info(&format!("Failed: {}", summary.failed_runs));
    log.info(&format!(
        "Elapsed time: {}s",
        crate::statistical::ecmascript::to_fixed(elapsed / 1000.0, 2)
    ));
    if !summary.errors.is_empty() {
        log.warn(&format!("Errors encountered: {}", summary.errors.len()));
        for failure in summary.errors.iter().take(5) {
            log.warn(&format!("  - {}: {}", failure.run_id, failure.error));
        }
        if summary.errors.len() > 5 {
            log.warn(&format!("  ... and {} more", summary.errors.len() - 5));
        }
    }

    let output = raw.get("output");
    let setting = |key: &str| output.and_then(|o| o.get(key));
    let directory = options
        .output
        .as_deref()
        .or_else(|| setting("path").and_then(Value::as_str))
        .unwrap_or("./results");
    let format = options
        .format
        .as_deref()
        .or_else(|| setting("format").and_then(Value::as_str))
        .unwrap_or("json-pretty");
    let pretty = format == "json-pretty";
    let aggregate =
        !options.no_aggregate && setting("aggregate").and_then(Value::as_bool) != Some(false);
    let name = &config.experiment.name;
    let path = |kind: &str| {
        format!(
            "{directory}/{}",
            output_filename(name, kind, platform.clock.as_ref())
        )
    };

    log.subheader("Writing results...");
    let results_path = path("results");
    let batch = ResultFile {
        version: "1.0.0",
        timestamp: platform.clock.timestamp(),
        count: summary.results.len(),
        results: &summary.results,
    };
    write_json(host, &results_path, &batch, pretty).await?;
    log.info(&format!("Results written to: {results_path}"));

    let pipeline = AggregationPipelineOptions {
        group_by_case_class: true,
        compute_comparisons: true,
        ..AggregationPipelineOptions::default()
    };
    if aggregate && !summary.results.is_empty() {
        log.subheader("Aggregating results...");
        let aggregates = aggregate_results(&summary.results, &pipeline);
        let file = create_aggregation_output(
            aggregates.clone(),
            &summary.results,
            platform.clock.timestamp(),
        );
        let aggregates_path = path("aggregates");
        write_json(host, &aggregates_path, &file, pretty).await?;
        log.info(&format!("Aggregates written to: {aggregates_path}"));
        log.info("");
        log.subheader("Aggregation Summary");
        for aggregate in &aggregates {
            describe_aggregate_brief(log, aggregate);
        }
    }

    if !evaluators.is_empty() {
        log.subheader("Evaluating...");
        let input = EvaluatorInput {
            aggregates: aggregate_results(&summary.results, &pipeline),
            raw_results: Some(summary.results),
            source: results_path,
        };
        for (index, (kind, prepared)) in evaluators.iter().enumerate() {
            let (evaluation, _) = prepared
                .run(&input, platform.clock.as_ref())
                .map_err(|error| HostError(error.to_string()))?;
            let evaluation_path = path(&format!("evaluation-{kind}-{}", index + 1));
            write_json(host, &evaluation_path, &evaluation, pretty).await?;
            log.info(&format!("Evaluation written to: {evaluation_path}"));
        }
    }
    log.info("");
    log.info("Experiment completed successfully!");
    Ok(())
}

/// Write `content`, first creating the directory that holds it.
pub(super) async fn write_with_directory<V: HostValue>(
    host: &dyn CliHost<V>,
    path: &str,
    content: &str,
) -> HostResult<()> {
    // As in 2.x, a directory that cannot be made is reported by the write that needs it.
    let _ = host.file_system().create_dir_all(&host.parent(path)).await;
    write_file(host, path, content).await
}
