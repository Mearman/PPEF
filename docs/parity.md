# Parity with PPEF 2.x

What each export and command of the TypeScript package `ppef@2.0.3` became in the Rust crate. Behaviour is checked against output recorded from that release (`fixtures/recorded/`). The names the npm and Python packages use are listed in [javascript.md](javascript.md) and [python.md](python.md).

## Command line

Implemented in `ppef::cli`.

| 2.x | Now |
| --- | --- |
| `ppef <config>` | the same |
| `run` with `-o`, `-f`, `--no-aggregate`, `-j`, `-v`, `-q`, `--dry-run`, `--unsafe-in-process` | the same |
| `validate`, `plan` | the same |
| `aggregate` with `-o`, `-f`, `--group-by-case-class`, `--compute-comparisons` | the same |
| `evaluate` with `-t`, `-c`, `-o`, `-f` (`json`, `json-pretty`, `latex`, `markdown`), `-v` | the same |
| `-h`, `-V`, usage errors, exit codes | the same |
| none | `schema [-o path]`, which writes `ppef.schema.json` |

The native `ppef` binary runs binary subjects with JSON case and metrics definitions. JavaScript modules need the npm package's `ppef`, and Python modules the Python package's.

## Exports

### `types`, `claims`

| 2.x | Rust |
| --- | --- |
| `ArtefactReference`, `CorrectnessResult`, `EvaluationCase`, `EvaluationResult`, `FailureType`, `Provenance`, `RankedItem`, `ResultBatch`, `ResultMetrics`, `ResultOutputs`, `RunContext`, `SutRegistration`, `SutRole` | `ppef::types` |
| `CaseDefinition`, `SutDefinition` | `host::{CaseDefinition, SutDefinition}` |
| `SutFactory` | `registry::FnSutDefinition::new` takes the closure |
| `CaseInputs`, `Primitive` | dropped: `EvaluationCase::inputs` is a `serde_json::Value`, so there is no separate type for its shape or its scalars |
| `AggregatedResult`, `AggregationOutput`, `AggregationPipelineOptions`, `ComparisonMetrics`, `CoverageMetrics`, `SummaryStats` | `ppef::aggregation` |
| `ClaimBase`, `ClaimEvaluation`, `ClaimEvaluationSummary`, `ClaimEvidence`, `ClaimSetting`, `ComparisonDirection`, `DocumentedClaim`, `EvaluationClaim`, `IntervalClaim`, `MeasuredClaim`, `PointClaim`, `ScopeSelection`, `SettingEvaluation`, `ValidityScope` | `ppef::claims` |
| `ClaimStatus` | `renderers::ClaimStatus` |
| `PerturbationConfig`, `PerturbationType`, `RobustnessMetrics`, `RobustnessAnalysisOutput`, `RobustnessAnalysisResult` | `robustness::{PerturbationConfig, RobustnessMetrics, RobustnessAnalysisOutput, RobustnessAnalysisResult}`; `PerturbationType` is `PerturbationKind` |
| `ClaimsEvaluatorConfig`, `EvaluationContext`, `EvaluationOutput`, `EvaluationSummary`, `ExploratoryEvaluationSummary`, `ExploratoryEvaluatorConfig`, `MetricsCriterion`, `MetricsCriterionResult`, `MetricsCriterionType`, `MetricsEvaluationSummary`, `MetricsEvaluatorConfig`, `RobustnessEvaluatorConfig`, `ValidationResult`, `CaseClassEffect`, `MetricCorrelation`, `MetricDirection`, `PairwiseComparison`, `SutMetricRanking` | `ppef::evaluators` |
| `IEvaluator` | `evaluators::Evaluator` |
| `ClaimsEvaluatorData`, `MetricsEvaluatorData`, `RobustnessEvaluatorData`, `ExploratoryEvaluatorData`, `CustomEvaluatorData` | dropped: the data of `EvaluationOutput<T>` is its type parameter, so no alias is needed |
| `EvaluationType`, `EvaluatorConfig`, `CustomEvaluatorConfig` | dropped: `prepare_evaluator` takes the type name and the configuration as JSON, and a custom evaluator implements `Evaluator` |

### `registry`

| 2.x | Rust |
| --- | --- |
| `SUTRegistry`, `CaseRegistry` | `registry::{SutRegistry, CaseRegistry}` |
| `sutRegistry`, `caseRegistry` | dropped: process-wide registries of host values cannot be shared between threads, so create a registry |

### `executor`

| 2.x | Rust |
| --- | --- |
| `canonicalize`, `generateRunId`, `generateConfigHash`, `validateRunId`, `parseRunId`, `RunIdInputs` | `executor::run_id` |
| `Executor`, `ExecutorConfig`, `PlannedRun`, `ExecutionProgress`, `ExecutionSummary` | `executor` |
| `DEFAULT_EXECUTOR_CONFIG`, `createExecutor` | `ExecutorConfig::default()`, `Executor::new` |
| `forceInProcess`, `baseDir` | dropped: the core runs in process, and front ends isolate workers |
| `CheckpointManager`, `CheckpointData`, `CheckpointManagerOptions`, `createFileCheckpointManager` | `checkpoint::{CheckpointManager, CheckpointData}` |
| `CheckpointStorage`, `FileStorage`, `GitStorage`, `CheckpointMode`, `getGitNamespace`, `createCheckpointStorage`, `getGitCommit` | `executor::storage` |
| `FileSystem`, `NodeFileSystem` | `storage::{FileSystem, NativeFileSystem}` |
| `Lock`, `InMemoryLock` | dropped: the checkpoint manager holds its own lock |
| `MemoryMonitor`, `MemoryStats`, `MemoryWarningLevel`, `MemoryMonitorConfig` | `executor::memory` |
| Global memory monitor helpers | dropped: global state; create a `MemoryMonitor` |
| `calculateResources`, `calculateResourcesSync`, `ResourceLimits` | `executor::resources` |
| `shardPath`, `WorkerThreadsExecutor`, `executeWithWorkerThreads`, worker response types | `executor::shard`, and `executor::threaded::run_threaded` for Rust users |
| `ParallelExecutor`, `executeParallel`, `generateWorkerNames` | dropped: they pass options the command line does not have |
| `WorkerExecutor`, worker message, factory, path and port types | dropped: module loading for Node worker threads, which belongs to the npm package |
| `SerializedCase`, `SerializedSut`, `RunBatch`, `ParallelExecutorOptions`, `WorkerThreadsExecutorOptions`, `IWorker`, `IWorkerFactory`, `IWorkerEntryPath`, `IModuleLoader`, `IParentPort`, `WorkerFactory`, `WorkerEntryPath`, `WorkerMessage`, `WorkerResponse`, `WorkerOutputMessage`, `WorkerSuccessMessage`, `WorkerErrorMessage` | dropped with the Node worker threads they describe; `executor::shard` carries the runs and results between workers |
| `ILogger`, `ConsoleLogger` | `executor::platform::{Logger, StderrLogger}` |
| `BinarySut`, `createBinarySut`, `BinarySutConfig`, `CreateBinarySutOptions` | `executor::binary` |

### `collector`

| 2.x | Rust |
| --- | --- |
| `ResultCollector`, `resultCollector`, `ResultFilter`, `AggregationOptions`, `ValidationError` | `collector` (`resultCollector` is `RESULT_COLLECTOR`) |
| `SchemaValidationResult` | `collector::SchemaValidation` |
| `validateResult`, `validateCase`, `validateSutRegistration`, `SchemaValidation` | `collector` |
| `deepFreeze` | dropped: ownership prevents mutation |

### `statistical`

Every function, constant and type keeps its name in Rust case under `ppef::statistical`: `mann_whitney_u_test`, `normal_cdf`, `cohens_d`, `cohens_dz`, `confidence_interval`, `bootstrap_mean_interval`, `bootstrap_independent_difference_interval`, `wilcoxon_signed_rank`, `benjamini_hochberg`, `create_random`.

Also: `mannWhitneyUTest` is `mann_whitney_u_test`, `bootstrapMeanInterval` `bootstrap_mean_interval`, `bootstrapIndependentDifferenceInterval` `bootstrap_independent_difference_interval`, `benjaminiHochberg` `benjamini_hochberg`, `cohensD` `cohens_d`, `cohensDz` `cohens_dz`, `confidenceInterval` `confidence_interval`, `normalCDF` `normal_cdf`, `createRandom` `create_random`, `WilcoxonResult`, `ConfidenceInterval`, `BootstrapOptions`, `WILCOXON_EXACT_LIMIT`, `DEFAULT_BOOTSTRAP_ITERATIONS`, `DEFAULT_BOOTSTRAP_SEED` and `DEFAULT_CONFIDENCE_LEVEL` keep their names.

### `aggregation`, `renderers`

| 2.x | Rust |
| --- | --- |
| `computeSummaryStats`, `computeSpeedup`, `computeMaxSpeedup`, `computeComparison`, `computeRankings`, `aggregateResults`, `createAggregationOutput` | `ppef::aggregation`, in Rust case |
| `LaTeXRenderer`, `createLatexRenderer`, `escapeLatex`, `LaTeXRendererOptions` | `renderers::{LatexRenderer, create_latex_renderer, escape_latex, LatexRendererOptions}` |
| `Renderer`, `ColumnSpec`, `TableRenderSpec`, `RenderOutput`, `ClaimStatusDisplay`, `LATEX_CLAIM_STATUS`, `UNICODE_CLAIM_STATUS` | `ppef::renderers` |

### `evaluators`, `robustness`, `schemas`

| 2.x | Rust |
| --- | --- |
| `ClaimsEvaluator`, `MINIMUM_OBSERVATIONS`, `MetricsEvaluator`, `RobustnessEvaluator`, `ExploratoryEvaluator`, `EvaluatorRegistry` | `ppef::evaluators` (the registry is a value, not a static) |
| `Perturbation`, `createPerturbation`, `getPerturbation`, `PERTURBATIONS`, `edgeRemovalPerturbation`, `nodeRemovalPerturbation`, `seedShiftPerturbation`, `weightNoisePerturbation` | `ppef::robustness` (the last four are `EDGE_REMOVAL`, `NODE_REMOVAL`, `SEED_SHIFT`, `WEIGHT_NOISE`) |
| `JsonSchemaValidator`, `createValidator`, `formatValidationErrors` | `schemas::JsonSchemaCompiler` |

## Exports of the subpaths

Names reachable only through a subpath such as `ppef/executor/memory-monitor`.

| 2.x | Rust |
| --- | --- |
| `SUT` | `host::{SutDefinition, Sut}` |
| `SutInstance`, `SUTResult` | dropped: `Sut::run` returns the value itself |
| `BinarySutFactory` | `executor::binary`, through `FnSutDefinition` |
| `CheckpointConfig`, `CheckpointShard`, `WorkerIdentity` | `executor::checkpoint::CheckpointManager` and `executor::shard` |
| `DEFAULT_MEMORY_CONFIG` | `executor::memory::MemoryMonitorConfig::default()` |
| `checkMemoryUsage`, `getMemoryStats`, `getGlobalMemoryMonitor` | dropped: global state; create a `MemoryMonitor` |
| `IChildProcess`, `IProcessSpawner`, `ISystemInfo`, `ProcessSpawner`, `SpawnOptions`, `SystemInfo`, `WorkerConfig`, `RunConfig`, `RegistryManifest`, `IDatasetsModule`, `IEvaluateModule`, `IExecutorModule`, `IRegistryModule`, `ISutRegistry`, `ISutsModule` | dropped: internals of the Node worker and process executors |
| `AggregatedResultSchema`, `AggregationOutputSchema`, `CaseClassEffectSchema`, `ClaimEvaluationSchema`, `ClaimEvaluationSummarySchema`, `ClaimEvidenceSchema`, `ClaimStatusSchema`, `ComparisonMetricsSchema`, `CorrectnessResultSchema`, `CoverageMetricsSchema`, `EvaluationClaimOutputSchema`, `EvaluationResultSchema`, `ExploratoryEvaluationSummarySchema`, `FailureTypeSchema`, `MetricCorrelationSchema`, `MetricsCriterionOutputSchema`, `MetricsCriterionResultSchema`, `MetricsEvaluationSummarySchema`, `PairwiseComparisonSchema`, `ProvenanceSchema`, `RankedItemSchema`, `ResultBatchSchema`, `ResultMetricsSchema`, `ResultOutputsSchema`, `RobustnessAnalysisOutputSchema`, `RobustnessAnalysisResultSchema`, `RobustnessMetricsSchema`, `RunContextSchema`, `SummaryStatsSchema`, `SutMetricRankingSchema` | the Rust type of the same name without `Schema`; `ppef_schema()` and `ppef.schema.json` hold the schemas of the files, with these as their parts |

## Not carried over

- The `examples/` programs: they were TypeScript and Python source. The programs in [rust.md](rust.md), [python.md](python.md) and [javascript.md](javascript.md) replace them and are run in CI.
- Release on merge (semantic-release): publishing is the `Release` workflow, started by hand.
- The hand-written Python package: `ppef-eval` is a binding of the same crate, described in [python.md](python.md).

## Behaviour that differs

Fixed rather than reproduced:

- Worker execution ignored the configured metrics extractor ([#45](https://github.com/Mearman/PPEF/issues/45)), and each worker ran the whole plan.
- `--no-aggregate`, `output.format` under `run`, and repetitions and binary subjects under `plan` had no effect.
- A second Git checkpoint on one commit failed, and checkpoint history was always empty.
- `aggregate` without `-o` overwrote its input when the name had no `-results-` in it; it now writes `<name>-aggregates.json`.
- A binary subject that exited without reading a large input crashed the process.
- `wilcoxonSignedRank` looped forever on a `NaN` difference; it now returns `NaN`.
- The package required `typescript@5.0.0` as a peer dependency, which does not exist ([#46](https://github.com/Mearman/PPEF/issues/46)).

Changed:

- Messages from the operating system, the JSON parser and the JSON Schema compiler are worded differently, and several schema violations may be listed in another order.
- `--dry-run` lists subject names, a non-numeric `--jobs` is rejected, and `run -v` prints no stack trace.
- `aggregate` and `evaluate` reject result files that do not have the result structure.
- A perturbed case lists its properties in the order of the type, not of the object given.
- Empty or zero case resources are cached like any other.
