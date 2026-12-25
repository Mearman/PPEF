//! The executor: plans runs and carries them out on one task.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::panic::AssertUnwindSafe;
use std::rc::Rc;

use futures::FutureExt;
use futures::future::{Either, LocalBoxFuture, join_all, select};
use futures::lock::Mutex;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::memory::{
    MemoryMonitor, MemoryMonitorConfig, MemoryWarningLevel, emergency_threshold_mb,
};
use super::platform::Platform;
use super::run_id::{RunIdInputs, generate_run_id};
use crate::host::{
    CaseDefinition, HostError, HostResult, HostValue, MetricsExtractor, SutDefinition,
};
use crate::types::{
    CorrectnessResult, EvaluationResult, FailureType, Provenance, ResultMetrics, ResultOutputs,
    RunContext,
};

const NOT_FOUND: &str = "SUT or case not found";

/// Compiled form of a JSON schema.
pub trait SchemaValidator {
    /// One `path: message` entry per violation, with `(root)` as the path of the value itself; empty when valid.
    fn validate(&self, value: &Value) -> Vec<String>;
}

/// Compiles the JSON schemas of a configuration. The core has no implementation; the host supplies one.
pub trait SchemaCompiler {
    /// Compile `schema`.
    ///
    /// # Errors
    /// Returns why the schema cannot be compiled.
    fn compile(&self, schema: &Value) -> HostResult<Box<dyn SchemaValidator>>;
}

/// Why an execution could not be completed.
#[derive(Debug, Clone, thiserror::Error)]
pub enum ExecutorError {
    /// A run failed while `continue_on_error` was off; the message is that of the failure.
    #[error("{0}")]
    Run(HostError),
    /// A schema is configured and the platform has no schema compiler.
    #[error("A JSON schema is configured but no schema compiler is available")]
    SchemaCompilerMissing,
    /// A configured schema does not compile.
    #[error("{0}")]
    Schema(HostError),
}

/// Configuration of an [`Executor`]; the JSON form is the `executor` object of an experiment file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ExecutorConfig {
    /// Carry on after a failed run.
    pub continue_on_error: bool,
    /// Repetitions of each subject and case pair.
    pub repetitions: u32,
    /// The seed of repetition `i` is `seed_base + i`.
    pub seed_base: f64,
    /// Limit for loading a resource and for each run, in milliseconds; 0 means none.
    pub timeout_ms: u64,
    /// Record git state, timestamp and memory in each result.
    pub collect_provenance: bool,
    /// Number of runs in progress at once; `None` or 1 is sequential.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub concurrency: Option<usize>,
    pub monitor_memory: bool,
    /// Unset, the warning level is never reported.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_warning_threshold_mb: Option<f64>,
    /// Unset, the critical level is never reported.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_critical_threshold_mb: Option<f64>,
    /// Unset, 80% of the platform's memory limit, or of 16 GB without one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub memory_emergency_threshold_mb: Option<f64>,
    /// Fail the run during which usage first becomes critical.
    pub abort_on_memory_critical: bool,
    /// Schema of every case's inputs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input_schema: Option<Value>,
    /// Schema of every subject's result.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_schema: Option<Value>,
    /// Per subject replacements of `output_schema`.
    #[serde(skip_serializing_if = "IndexMap::is_empty")]
    pub sut_output_schemas: crate::json::Table<Value>,
    /// Per case replacements of `input_schema`.
    #[serde(skip_serializing_if = "IndexMap::is_empty")]
    pub case_input_schemas: crate::json::Table<Value>,
}

impl Default for ExecutorConfig {
    fn default() -> Self {
        Self {
            continue_on_error: true,
            repetitions: 1,
            seed_base: 42.0,
            timeout_ms: 0,
            collect_provenance: true,
            concurrency: None,
            monitor_memory: true,
            memory_warning_threshold_mb: None,
            memory_critical_threshold_mb: None,
            memory_emergency_threshold_mb: None,
            abort_on_memory_critical: false,
            input_schema: None,
            output_schema: None,
            sut_output_schemas: IndexMap::new(),
            case_input_schemas: IndexMap::new(),
        }
    }
}

/// One run of a plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct PlannedRun {
    pub run_id: String,
    pub sut_id: String,
    pub case_id: String,
    pub repetition: u32,
    pub seed: f64,
    /// Configuration overrides for the subject.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config: Option<crate::json::JsonObject>,
}

/// A run that failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct RunError {
    pub run_id: String,
    pub error: String,
}

/// Progress after a completed run.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ExecutionProgress {
    pub total: usize,
    pub completed: usize,
    pub failed: usize,
    pub current_sut: String,
    pub current_case: String,
    pub current_repetition: u32,
    pub elapsed_ms: f64,
}

/// What an execution produced.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ExecutionSummary {
    pub total_runs: usize,
    pub successful_runs: usize,
    pub failed_runs: usize,
    pub elapsed_ms: f64,
    /// One record per attempted run whose subject and case exist, including failed runs.
    pub results: Vec<EvaluationResult>,
    pub errors: Vec<RunError>,
}

/// Callbacks of an execution. `()` ignores both.
pub trait RunObserver {
    /// Called with each result of a run that did not fail, one call at a time; an error marks the run failed.
    fn on_result<'a>(
        &'a self,
        _result: &'a EvaluationResult,
    ) -> LocalBoxFuture<'a, HostResult<()>> {
        Box::pin(async { Ok(()) })
    }

    /// Called after each successful run.
    fn on_progress(&self, _progress: &ExecutionProgress) {}
}

impl RunObserver for () {}

/// The subjects, cases and metrics extractor of an experiment.
pub struct Definitions<V: HostValue> {
    pub suts: Vec<Rc<dyn SutDefinition<V>>>,
    pub cases: Vec<Rc<dyn CaseDefinition<V>>>,
    pub metrics: Rc<dyn MetricsExtractor<V>>,
}

#[derive(Default)]
struct Tally {
    results: Vec<EvaluationResult>,
    errors: Vec<RunError>,
    completed: usize,
    failed: usize,
}

impl Tally {
    fn fail(&mut self, run_id: &str, error: String) {
        self.errors.push(RunError {
            run_id: run_id.to_owned(),
            error,
        });
        self.failed += 1;
    }
}

struct Batch<'a, V: HostValue> {
    suts: HashMap<&'a str, &'a dyn SutDefinition<V>>,
    cases: HashMap<&'a str, &'a dyn CaseDefinition<V>>,
    metrics: &'a dyn MetricsExtractor<V>,
    observer: &'a dyn RunObserver,
    total: usize,
    start_ms: f64,
    tally: RefCell<Tally>,
    observing: Mutex<()>,
}

/// Runs subjects against cases. Loaded resources are cached for the life of the executor.
///
/// A panic in host code is recorded as a failed run on targets that unwind. On `wasm32-unknown-unknown` a panic aborts the instance, so crash isolation there belongs to the bindings.
pub struct Executor<V: HostValue> {
    config: ExecutorConfig,
    platform: Platform,
    inputs: RefCell<HashMap<String, V>>,
    memory: Option<MemoryMonitor>,
    default_input: Option<Box<dyn SchemaValidator>>,
    default_output: Option<Box<dyn SchemaValidator>>,
    case_inputs: HashMap<String, Box<dyn SchemaValidator>>,
    sut_outputs: HashMap<String, Box<dyn SchemaValidator>>,
}

impl<V: HostValue> Executor<V> {
    /// Compile the configured schemas and set up memory monitoring.
    ///
    /// # Errors
    /// Returns [`ExecutorError::SchemaCompilerMissing`] or [`ExecutorError::Schema`].
    pub fn new(config: ExecutorConfig, platform: Platform) -> Result<Self, ExecutorError> {
        let compile = |schema: &Value| {
            let compiler = platform
                .schemas
                .as_ref()
                .ok_or(ExecutorError::SchemaCompilerMissing)?;
            compiler.compile(schema).map_err(ExecutorError::Schema)
        };
        let compile_all = |schemas: &IndexMap<String, Value>| {
            schemas
                .iter()
                .map(|(id, schema)| Ok((id.clone(), compile(schema)?)))
                .collect::<Result<HashMap<_, _>, ExecutorError>>()
        };
        let default_input = config.input_schema.as_ref().map(&compile).transpose()?;
        let default_output = config.output_schema.as_ref().map(&compile).transpose()?;
        let case_inputs = compile_all(&config.case_input_schemas)?;
        let sut_outputs = compile_all(&config.sut_output_schemas)?;
        let memory = platform
            .memory
            .as_ref()
            .filter(|_| config.monitor_memory)
            .map(|probe| {
                let monitor = MemoryMonitorConfig {
                    warning_threshold_mb: config.memory_warning_threshold_mb,
                    critical_threshold_mb: config.memory_critical_threshold_mb,
                    emergency_threshold_mb: config
                        .memory_emergency_threshold_mb
                        .unwrap_or_else(|| emergency_threshold_mb(platform.memory_limit_mb)),
                    verbose: true,
                };
                MemoryMonitor::new(
                    monitor,
                    Rc::clone(probe),
                    Rc::clone(&platform.clock),
                    Rc::clone(&platform.logger),
                )
            });
        Ok(Self {
            config,
            platform,
            inputs: RefCell::new(HashMap::new()),
            memory,
            default_input,
            default_output,
            case_inputs,
            sut_outputs,
        })
    }

    /// The configuration in force.
    pub fn config(&self) -> &ExecutorConfig {
        &self.config
    }

    /// Every run of the experiment, subject-major, then case, then repetition.
    pub fn plan(
        &self,
        suts: &[Rc<dyn SutDefinition<V>>],
        cases: &[Rc<dyn CaseDefinition<V>>],
    ) -> Vec<PlannedRun> {
        let mut runs = Vec::new();
        for sut in suts {
            for case in cases {
                for repetition in 0..self.config.repetitions {
                    let sut_id = sut.registration().id.clone();
                    let case_id = case.case().case_id.clone();
                    let seed = self.config.seed_base + f64::from(repetition);
                    let run_id = generate_run_id(&RunIdInputs {
                        sut_id: sut_id.clone(),
                        case_id: case_id.clone(),
                        seed: Some(seed),
                        config_hash: None,
                        repetition: Some(f64::from(repetition)),
                    });
                    runs.push(PlannedRun {
                        run_id,
                        sut_id,
                        case_id,
                        repetition,
                        seed,
                        config: None,
                    });
                }
            }
        }
        runs
    }

    /// Carry out `planned`, or the whole plan when it is `None`.
    ///
    /// With `concurrency` above 1 the runs proceed in successive groups of that size and results are in completion order.
    ///
    /// # Errors
    /// Returns [`ExecutorError::Run`] for the first failure when `continue_on_error` is off; runs of the same group finish first.
    pub async fn execute(
        &self,
        definitions: &Definitions<V>,
        planned: Option<&[PlannedRun]>,
        observer: &dyn RunObserver,
    ) -> Result<ExecutionSummary, ExecutorError> {
        let start_ms = self.platform.clock.monotonic_ms();
        let all;
        let planned = match planned {
            Some(planned) => planned,
            None => {
                all = self.plan(&definitions.suts, &definitions.cases);
                &all
            }
        };
        let batch = Batch {
            suts: definitions
                .suts
                .iter()
                .map(|sut| (sut.registration().id.as_str(), sut.as_ref()))
                .collect(),
            cases: definitions
                .cases
                .iter()
                .map(|case| (case.case().case_id.as_str(), case.as_ref()))
                .collect(),
            metrics: definitions.metrics.as_ref(),
            observer,
            total: planned.len(),
            start_ms,
            tally: RefCell::new(Tally::default()),
            observing: Mutex::new(()),
        };
        let group = self.config.concurrency.unwrap_or(1).max(1);
        for runs in planned.chunks(group) {
            let first_error = RefCell::new(None);
            let (batch, failures) = (&batch, &first_error);
            join_all(runs.iter().map(|run| async move {
                if let Err(error) = self.process(batch, run).await {
                    failures.borrow_mut().get_or_insert(error);
                }
            }))
            .await;
            if let Some(error) = first_error.into_inner() {
                return Err(ExecutorError::Run(error));
            }
        }
        let tally = batch.tally.into_inner();
        let mut summary = ExecutionSummary {
            total_runs: planned.len(),
            successful_runs: tally.completed,
            failed_runs: tally.failed,
            elapsed_ms: self.platform.clock.monotonic_ms() - start_ms,
            results: tally.results,
            errors: tally.errors,
        };
        self.record_failures(&mut summary, planned, &definitions.suts, &definitions.cases);
        Ok(summary)
    }

    /// Process one run, returning its error only when the execution must stop.
    async fn process(&self, batch: &Batch<'_, V>, run: &PlannedRun) -> Result<(), HostError> {
        let (Some(sut), Some(case)) = (
            batch.suts.get(run.sut_id.as_str()),
            batch.cases.get(run.case_id.as_str()),
        ) else {
            batch
                .tally
                .borrow_mut()
                .fail(&run.run_id, NOT_FOUND.to_owned());
            return Ok(());
        };
        let attempt = AssertUnwindSafe(self.execute_run(run, *sut, *case, batch.metrics))
            .catch_unwind()
            .await
            .unwrap_or_else(|panic| {
                let message = panic
                    .downcast_ref::<&str>()
                    .map(|text| (*text).to_owned())
                    .or_else(|| panic.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "panic".to_owned());
                Err(HostError(message))
            });
        let outcome = match attempt {
            Ok(result) => {
                let _one_at_a_time = batch.observing.lock().await;
                batch.tally.borrow_mut().results.push(result.clone());
                let observed = batch.observer.on_result(&result).await;
                if observed.is_ok() {
                    let progress = {
                        let mut tally = batch.tally.borrow_mut();
                        tally.completed += 1;
                        ExecutionProgress {
                            total: batch.total,
                            completed: tally.completed,
                            failed: tally.failed,
                            current_sut: run.sut_id.clone(),
                            current_case: run.case_id.clone(),
                            current_repetition: run.repetition,
                            elapsed_ms: self.platform.clock.monotonic_ms() - batch.start_ms,
                        }
                    };
                    batch.observer.on_progress(&progress);
                }
                observed
            }
            Err(error) => Err(error),
        };
        match outcome {
            Ok(()) => Ok(()),
            Err(error) => {
                batch.tally.borrow_mut().fail(&run.run_id, error.0.clone());
                if self.config.continue_on_error {
                    Ok(())
                } else {
                    Err(error)
                }
            }
        }
    }

    /// Give every failed run a result record, so that a claim can tell a run that was made and yielded nothing (inconclusive) from one that was never made (pending).
    ///
    /// Failed runs are not passed to [`RunObserver::on_result`], so a resumed execution retries them.
    pub fn record_failures(
        &self,
        summary: &mut ExecutionSummary,
        planned: &[PlannedRun],
        suts: &[Rc<dyn SutDefinition<V>>],
        cases: &[Rc<dyn CaseDefinition<V>>],
    ) {
        let mut recorded: HashSet<String> = summary
            .results
            .iter()
            .map(|result| result.run.run_id.clone())
            .collect();
        let by_id: HashMap<&str, &PlannedRun> = planned
            .iter()
            .map(|run| (run.run_id.as_str(), run))
            .collect();
        for failure in &summary.errors {
            let Some(run) = by_id.get(failure.run_id.as_str()) else {
                continue;
            };
            let Some(sut) = suts.iter().find(|sut| sut.registration().id == run.sut_id) else {
                continue;
            };
            let Some(case) = cases.iter().find(|case| case.case().case_id == run.case_id) else {
                continue;
            };
            if !recorded.insert(failure.run_id.clone()) {
                continue;
            }
            let failure_type = if failure.error.contains("Timeout") {
                FailureType::Timeout
            } else {
                FailureType::Exception
            };
            let mut record = Self::record(
                run,
                sut.as_ref(),
                case.as_ref(),
                false,
                false,
                self.provenance(),
            );
            record.correctness.failure_type = Some(failure_type);
            record.outputs.summary = None;
            record.error = Some(failure.error.clone());
            summary.results.push(record);
        }
    }

    fn provenance(&self) -> Provenance {
        let runtime = self.platform.provenance.runtime();
        if !self.config.collect_provenance {
            return Provenance {
                runtime,
                ..Provenance::default()
            };
        }
        let git = self.platform.provenance.git_state();
        Provenance {
            runtime,
            git_commit: git.commit,
            dirty: Some(git.dirty),
            timestamp: Some(self.platform.clock.timestamp()),
            ..Provenance::default()
        }
    }

    /// A result with empty outputs summary and no metrics.
    fn record(
        run: &PlannedRun,
        sut: &dyn SutDefinition<V>,
        case: &dyn CaseDefinition<V>,
        produced_output: bool,
        valid: bool,
        provenance: Provenance,
    ) -> EvaluationResult {
        let registration = sut.registration();
        let mut config = registration.config.clone();
        config.extend(run.config.clone().unwrap_or_default());
        // Results hold only primitive configuration values; anything nested is recorded as its JSON text.
        for value in config.values_mut() {
            if value.is_array() || value.is_object() {
                *value = Value::String(
                    crate::json::to_string(value).expect("a JSON value always serialises"),
                );
            }
        }
        EvaluationResult {
            run: RunContext {
                run_id: run.run_id.clone(),
                sut: run.sut_id.clone(),
                sut_role: registration.role,
                sut_version: Some(registration.version.clone()),
                case_id: run.case_id.clone(),
                case_class: case.case().case_class.clone(),
                config: Some(config),
                seed: Some(run.seed),
                repetition: Some(f64::from(run.repetition)),
            },
            correctness: CorrectnessResult {
                expected_exists: case.case().expected_output.is_some(),
                produced_output,
                valid,
                matches_expected: None,
                failure_type: None,
                notes: None,
            },
            outputs: ResultOutputs {
                summary: Some(Map::new()),
                ..ResultOutputs::default()
            },
            metrics: ResultMetrics::default(),
            provenance,
            error: None,
        }
    }

    /// Race `work` against the configured timeout. The delay starts once `work` has been polled, so time spent before its first suspension does not count.
    async fn within_timeout<T>(
        &self,
        work: impl Future<Output = HostResult<T>>,
        message: &str,
    ) -> HostResult<T> {
        let ms = self.config.timeout_ms;
        if ms == 0 {
            return work.await;
        }
        let delay = async { self.platform.timer.sleep(ms).await };
        match select(Box::pin(work), Box::pin(delay)).await {
            Either::Left((outcome, _)) => outcome,
            Either::Right(_) => Err(HostError(format!("{message} after {ms}ms"))),
        }
    }

    fn check_memory_before_run(&self) -> HostResult<()> {
        let Some(monitor) = &self.memory else {
            return Ok(());
        };
        let check = monitor.check();
        if check.changed
            && check.level == MemoryWarningLevel::Critical
            && self.config.abort_on_memory_critical
        {
            return Err(HostError(format!(
                "Memory critical threshold exceeded ({:.1}MB). Aborting execution.",
                check.stats.rss_mb
            )));
        }
        if check.level == MemoryWarningLevel::Emergency {
            return Err(HostError(
                "Memory at emergency level before execution. Aborting.".to_owned(),
            ));
        }
        Ok(())
    }

    async fn execute_run(
        &self,
        run: &PlannedRun,
        sut: &dyn SutDefinition<V>,
        case: &dyn CaseDefinition<V>,
        metrics: &dyn MetricsExtractor<V>,
    ) -> HostResult<EvaluationResult> {
        let start_ms = self.platform.clock.monotonic_ms();
        let elapsed = || self.platform.clock.monotonic_ms() - start_ms;
        let mut peak_bytes: f64 = 0.0;
        self.check_memory_before_run()?;

        let case_id = &case.case().case_id;
        let cached = self.inputs.borrow().get(case_id).cloned();
        let resource = match cached {
            Some(resource) => resource,
            None => {
                let resource = self
                    .within_timeout(case.get_input(), "Resource loading timeout")
                    .await?;
                self.inputs
                    .borrow_mut()
                    .insert(case_id.clone(), resource.clone());
                if let Some(monitor) = &self.memory {
                    peak_bytes = peak_bytes.max(monitor.stats().rss_bytes);
                }
                resource
            }
        };

        let inputs = V::fill_expander(&case.get_inputs()?, &resource);

        if let Some(validator) = self
            .case_inputs
            .get(&run.case_id)
            .or(self.default_input.as_ref())
        {
            let errors = validator.validate(&inputs.to_json().unwrap_or(Value::Null));
            if !errors.is_empty() {
                return Ok(self.invalid(run, sut, case, false, elapsed(), "Input", &errors));
            }
        }

        let instance = sut.create(run.config.as_ref())?;
        let output = self
            .within_timeout(instance.run(V::combine(&inputs, &resource)), "Timeout")
            .await?;

        if let Some(validator) = self
            .sut_outputs
            .get(&run.sut_id)
            .or(self.default_output.as_ref())
        {
            let errors = validator.validate(&output.to_json().unwrap_or(Value::Null));
            if !errors.is_empty() {
                return Ok(self.invalid(run, sut, case, true, elapsed(), "Output", &errors));
            }
        }

        let execution_time = elapsed();
        let mut final_bytes = 0.0;
        if let Some(monitor) = &self.memory {
            final_bytes = monitor.stats().rss_bytes;
            peak_bytes = peak_bytes.max(final_bytes);
        }
        let numeric = metrics.extract(&output)?;

        let mut provenance = self.provenance();
        provenance.execution_time_ms = Some(execution_time);
        if self.memory.is_some() && self.config.collect_provenance {
            provenance.peak_memory_bytes = Some(peak_bytes);
            provenance.final_memory_bytes = Some(final_bytes);
        }
        let mut result = Self::record(run, sut, case, true, true, provenance);
        result.metrics.numeric = numeric;
        Ok(result)
    }

    /// The result of a run whose inputs or output violate their schema.
    #[allow(clippy::too_many_arguments)]
    fn invalid(
        &self,
        run: &PlannedRun,
        sut: &dyn SutDefinition<V>,
        case: &dyn CaseDefinition<V>,
        produced_output: bool,
        execution_time: f64,
        side: &str,
        errors: &[String],
    ) -> EvaluationResult {
        let mut provenance = self.provenance();
        provenance.execution_time_ms = Some(execution_time);
        let mut result = Self::record(run, sut, case, produced_output, false, provenance);
        result.error = Some(format!(
            "{side} schema validation failed: {}",
            errors.join("; ")
        ));
        result
    }
}
