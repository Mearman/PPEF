//! The `validate`, `plan`, `aggregate`, `evaluate` and `schema` commands, and the console logger they share with `run`.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::args::{Command, EvaluateOptions};
use super::config::{LoadedConfig, load_config};
use super::definitions;
use super::host::{CliHost, Console};
use super::run::{executor_config, run, write_with_directory};
use crate::aggregation::{
    AggregatedResult, AggregationPipelineOptions, aggregate_results, create_aggregation_output,
};
use crate::evaluators::{EvaluationSummary, EvaluatorInput, prepare_evaluator};
use crate::executor::Executor;
use crate::host::{HostError, HostResult, HostValue};
use crate::renderers::{LatexRenderer, LatexRendererOptions, Renderer};
use crate::schemas::JsonSchemaCompiler;
use crate::statistical::ecmascript::to_fixed;
use crate::types::EvaluationResult;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Level {
    Silent,
    Info,
    Debug,
}

/// The messages of the 2.x logger. Warnings and errors go to standard output, as they did.
pub(super) struct Log<'a> {
    console: &'a dyn Console,
    level: Level,
}

impl<'a> Log<'a> {
    pub(super) fn new(console: &'a dyn Console, level: Level) -> Self {
        Self { console, level }
    }

    pub(super) fn info(&self, message: &str) {
        if self.level != Level::Silent {
            self.console.out(message);
        }
    }

    pub(super) fn debug(&self, message: &str) {
        if self.level == Level::Debug {
            self.console.out(&format!("[DEBUG] {message}"));
        }
    }

    pub(super) fn warn(&self, message: &str) {
        self.info(&format!("Warning: {message}"));
    }

    pub(super) fn error(&self, message: &str) {
        self.info(&format!("Error: {message}"));
    }

    pub(super) fn header(&self, title: &str) {
        self.info(&format!("\n=== {title} ==="));
    }

    pub(super) fn subheader(&self, title: &str) {
        self.info(&format!("--- {title}"));
    }
}

pub(super) async fn write_file<V: HostValue>(
    host: &dyn CliHost<V>,
    path: &str,
    content: &str,
) -> HostResult<()> {
    host.file_system().write_file(path, content).await
}

fn json_text<T: Serialize>(value: &T, pretty: bool) -> HostResult<String> {
    if pretty {
        crate::json::to_string_pretty(value, "  ")
    } else {
        crate::json::to_string(value)
    }
    .map_err(|error| HostError(error.to_string()))
}

pub(super) async fn write_json<V: HostValue, T: Serialize>(
    host: &dyn CliHost<V>,
    path: &str,
    value: &T,
    pretty: bool,
) -> HostResult<()> {
    write_with_directory(host, path, &json_text(value, pretty)?).await
}

fn aggregate_name(aggregate: &AggregatedResult) -> String {
    match aggregate.case_class.as_ref().filter(|c| !c.is_empty()) {
        Some(class) => format!("{} ({class})", aggregate.sut),
        None => aggregate.sut.clone(),
    }
}

/// The lines `run` prints for an aggregate.
pub(super) fn describe_aggregate_brief(log: &Log<'_>, aggregate: &AggregatedResult) {
    log.info(&format!("{}:", aggregate_name(aggregate)));
    log.info(&format!("  Runs: {}", aggregate.group.run_count));
    log.info(&format!("  Cases: {}", aggregate.group.case_count));
    for (metric, stats) in &aggregate.metrics {
        log.info(&format!(
            "  {metric}: mean={}, std={}",
            to_fixed(stats.mean, 2),
            to_fixed(stats.std.unwrap_or(0.0), 2)
        ));
    }
}

/// Report a command's failure and give the exit status.
fn finish(log: &Log<'_>, outcome: HostResult<u8>) -> u8 {
    outcome.unwrap_or_else(|error| {
        log.error(&error.0);
        1
    })
}

pub(super) async fn dispatch<V: HostValue>(command: Command, host: &dyn CliHost<V>) -> u8 {
    let log = Log::new(host, Level::Info);
    match command {
        Command::Run(options) => run(host, &options).await,
        Command::Validate { config } => finish(&log, validate(host, &log, &config).await),
        Command::Plan { config } => finish(&log, plan(host, &log, &config).await),
        Command::Aggregate {
            results,
            output,
            format,
        } => finish(
            &log,
            aggregate(host, &log, &results, output, format.as_deref()).await,
        ),
        Command::Evaluate(options) => {
            // An unknown type is a mistake in the command line, reported before any work.
            if !["claims", "robustness", "metrics", "exploratory", "custom"]
                .contains(&options.evaluation_type.as_str())
            {
                host.err(&format!(
                    "error: Invalid evaluation type: {}",
                    options.evaluation_type
                ));
                return 1;
            }
            finish(&log, evaluate(host, &log, &options).await)
        }
        Command::Schema { output } => finish(&log, schema(host, output.as_deref()).await),
    }
}

async fn schema<V: HostValue>(host: &dyn CliHost<V>, output: Option<&str>) -> HostResult<u8> {
    let text = crate::schemas::ppef_schema_text();
    match output {
        Some(path) => write_with_directory(host, path, &text).await?,
        None => host.out(text.trim_end_matches('\n')),
    }
    Ok(0)
}

/// How many properties a JSON Schema declares.
fn property_count(schema: &Value) -> usize {
    match schema.get("properties") {
        Some(Value::Object(properties)) => properties.len(),
        Some(Value::Array(properties)) => properties.len(),
        _ => 0,
    }
}

/// ECMAScript's text of a value, for the settings `validate` echoes.
fn shown(value: Option<&Value>, fallback: &str) -> String {
    match value {
        None | Some(Value::Null) => fallback.to_owned(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => crate::json::to_string(other).unwrap_or_default(),
    }
}

async fn validate<V: HostValue>(
    host: &dyn CliHost<V>,
    log: &Log<'_>,
    path: &str,
) -> HostResult<u8> {
    log.header("Configuration Validation");
    let LoadedConfig {
        config,
        raw,
        base_dir,
        config_path,
    } = load_config(host, path).await?;
    log.info(&format!("Configuration file: {config_path}"));
    log.info(&format!("Base directory: {base_dir}"));
    log.info(&format!("Experiment: {}", config.experiment.name));
    for (label, value) in [
        ("Description", &config.experiment.description),
        ("Version", &config.experiment.version),
    ] {
        if let Some(value) = value.as_ref().filter(|v| !v.is_empty()) {
            log.info(&format!("{label}: {value}"));
        }
    }
    log.subheader("SUTs");
    for sut in &config.suts {
        let registration = &sut.registration;
        log.info(&format!(
            "  - {} ({} v{})",
            sut.id, registration.name, registration.version
        ));
        log.info(&format!(
            "    Module: {} -> {}",
            sut.module, sut.export_name
        ));
        let role = serde_json::to_value(registration.role).unwrap_or_default();
        log.info(&format!("    Role: {}", shown(Some(&role), "")));
    }
    log.subheader("Cases");
    for case in &config.cases {
        log.info(&format!("  - {}", case.id));
        log.info(&format!(
            "    Module: {} -> {}",
            case.module, case.export_name
        ));
    }
    let lines = |section: &str, entries: &[(&str, &str, &str, &str)]| {
        for (label, key, fallback, unit) in entries {
            let value = raw.get(section).and_then(|s| s.get(key));
            log.info(&format!("  {label}: {}{unit}", shown(value, fallback)));
        }
    };
    log.subheader("Executor");
    lines(
        "executor",
        &[
            ("Repetitions", "repetitions", "default", ""),
            ("Seed base", "seedBase", "default", ""),
            ("Timeout", "timeoutMs", "default", "ms"),
            ("Concurrency", "concurrency", "sequential", ""),
            ("Continue on error", "continueOnError", "default", ""),
            ("Collect provenance", "collectProvenance", "default", ""),
        ],
    );
    log.subheader("Output");
    lines(
        "output",
        &[
            ("Path", "path", "./results", ""),
            ("Format", "format", "json-pretty", ""),
            ("Aggregate", "aggregate", "true", ""),
        ],
    );

    let mut errors = Vec::new();
    let mut compile = |label: String, schema: &Value, success: String| {
        match <JsonSchemaCompiler as crate::executor::SchemaCompiler>::compile(
            &JsonSchemaCompiler,
            schema,
        ) {
            Ok(_) => log.info(&success),
            Err(error) => errors.push(format!("{label}: {error}")),
        }
    };
    let declared = |key: &str| raw.get("schemas").and_then(|schemas| schemas.get(key));
    if let Some(schema) = declared("input") {
        log.info("");
        compile(
            "schemas.input".to_owned(),
            schema,
            format!(
                "Input schema: compiles OK ({} properties)",
                property_count(schema)
            ),
        );
    }
    if let Some(schema) = declared("output") {
        compile(
            "schemas.output".to_owned(),
            schema,
            format!(
                "Output schema: compiles OK ({} properties)",
                property_count(schema)
            ),
        );
    }
    for sut in &config.suts {
        if let Some(schema) = &sut.output_schema {
            compile(
                format!("suts[{}].outputSchema", sut.id),
                schema,
                format!("SUT \"{}\" output schema: compiles OK", sut.id),
            );
        }
    }
    for case in &config.cases {
        if let Some(schema) = &case.input_schema {
            compile(
                format!("cases[{}].inputSchema", case.id),
                schema,
                format!("Case \"{}\" input schema: compiles OK", case.id),
            );
        }
    }
    if !errors.is_empty() {
        log.subheader("Schema Compilation Errors");
        for error in &errors {
            log.error(&format!("  {error}"));
        }
        return Ok(1);
    }
    log.info("");
    log.info("Configuration is valid!");
    Ok(0)
}

async fn plan<V: HostValue>(host: &dyn CliHost<V>, log: &Log<'_>, path: &str) -> HostResult<u8> {
    log.header("Execution Plan");
    let loaded = load_config(host, path).await?;
    let (config, raw) = (&loaded.config, &loaded.raw);
    log.subheader("Loading SUTs...");
    let suts = definitions::suts(host, &loaded.base_dir, &config.suts).await?;
    log.subheader("Loading cases...");
    let cases = definitions::cases(host, &loaded.base_dir, &config.cases).await?;
    log.subheader("Planning runs...");
    let settings: Map<String, Value> = raw
        .get("executor")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let executor = Executor::<V>::new(executor_config(settings)?, host.platform())
        .map_err(|error| HostError(error.to_string()))?;
    let planned = executor.plan(&suts, &cases);
    log.info("");
    log.info(&format!("Total planned runs: {}", planned.len()));
    log.info("");
    let mut by_sut: IndexMap<&str, IndexMap<String, usize>> = IndexMap::new();
    for run in &planned {
        let class = cases
            .iter()
            .find(|case| case.case().case_id == run.case_id)
            .and_then(|case| case.case().case_class.clone())
            .unwrap_or_else(|| "uncategorized".to_owned());
        *by_sut
            .entry(run.sut_id.as_str())
            .or_default()
            .entry(class)
            .or_default() += 1;
    }
    for (sut, classes) in by_sut {
        log.subheader(sut);
        for (class, runs) in classes {
            log.info(&format!("  {class}: {runs} runs"));
        }
    }

    let declared: Vec<String> = ["input", "output"]
        .into_iter()
        .filter_map(|key| {
            let schema = raw.get("schemas")?.get(key)?;
            Some(format!("{key} ({} properties)", property_count(schema)))
        })
        .collect();
    let sut_overrides = config
        .suts
        .iter()
        .filter(|s| s.output_schema.is_some())
        .count();
    let case_overrides = config
        .cases
        .iter()
        .filter(|c| c.input_schema.is_some())
        .count();
    if !declared.is_empty() || sut_overrides > 0 || case_overrides > 0 {
        log.subheader("Schema Validation");
        if !declared.is_empty() {
            log.info(&format!("  Experiment-level: {}", declared.join(", ")));
        }
        if sut_overrides > 0 {
            log.info(&format!("  Per-SUT output overrides: {sut_overrides}"));
        }
        if case_overrides > 0 {
            log.info(&format!("  Per-case input overrides: {case_overrides}"));
        }
    }
    log.info("");
    log.info("Execution plan validated successfully!");
    Ok(0)
}

async fn read_json<V: HostValue>(host: &dyn CliHost<V>, path: &str) -> HostResult<Value> {
    let content = host.file_system().read_file(path).await?;
    serde_json::from_str(&content).map_err(|error| HostError(error.to_string()))
}

fn typed<T: for<'de> Deserialize<'de>>(value: &Value) -> HostResult<T> {
    T::deserialize(value).map_err(|error| HostError(error.to_string()))
}

async fn aggregate<V: HostValue>(
    host: &dyn CliHost<V>,
    log: &Log<'_>,
    path: &str,
    output: Option<String>,
    format: Option<&str>,
) -> HostResult<u8> {
    log.header("Aggregating Results");
    log.info(&format!("Reading results from: {path}"));
    let data = read_json(host, path).await?;
    let Some(results) = data.get("results").filter(|results| results.is_array()) else {
        return Err(HostError(
            "Invalid results file: missing or invalid 'results' array".to_owned(),
        ));
    };
    let results: Vec<EvaluationResult> = typed(results)?;
    log.info(&format!("Found {} results", results.len()));
    log.subheader("Computing aggregations...");
    let pipeline = AggregationPipelineOptions {
        group_by_case_class: true,
        compute_comparisons: true,
        ..AggregationPipelineOptions::default()
    };
    let aggregates = aggregate_results(&results, &pipeline);
    let file = create_aggregation_output(
        aggregates.clone(),
        &results,
        host.platform().clock.timestamp(),
    );
    let output = output.unwrap_or_else(|| aggregates_path(path));
    log.subheader("Writing aggregates...");
    // Anything but the two JSON formats means the default.
    write_json(host, &output, &file, format != Some("json")).await?;
    log.info(&format!("Aggregates written to: {output}"));
    log.info("");
    log.subheader("Aggregation Summary");
    for aggregate in &aggregates {
        log.info(&format!("{}:", aggregate_name(aggregate)));
        log.info(&format!("  Runs: {}", aggregate.group.run_count));
        log.info(&format!("  Cases: {}", aggregate.group.case_count));
        if !aggregate.metrics.is_empty() {
            log.info("  Metrics:");
            for (metric, stats) in &aggregate.metrics {
                log.info(&format!(
                    "    {metric}: mean={}, median={}, std={}",
                    to_fixed(stats.mean, 2),
                    to_fixed(stats.median, 2),
                    to_fixed(stats.std.unwrap_or(0.0), 2)
                ));
            }
        }
        if let Some(comparisons) = aggregate.comparisons.as_ref().filter(|c| !c.is_empty()) {
            log.info("  Comparisons:");
            for (baseline, comparison) in comparisons {
                log.info(&format!("    vs {baseline}:"));
                if let Some(p) = comparison.p_value {
                    log.info(&format!("      p-value: {}", to_fixed(p, 4)));
                }
                if let Some(effect) = comparison.effect_size {
                    log.info(&format!("      effect size: {}", to_fixed(effect, 4)));
                }
            }
        }
    }
    log.info("");
    log.info("Aggregation completed successfully!");
    Ok(0)
}

/// Where `aggregate` writes without `-o`: the input's name with `-results-` turned into `-aggregates-`, and otherwise the name with `-aggregates.json` appended, so the input is never the default.
fn aggregates_path(input: &str) -> String {
    if input.contains("-results-") {
        input.replacen("-results-", "-aggregates-", 1)
    } else {
        let stem = input.strip_suffix(".json").unwrap_or(input);
        format!("{stem}-aggregates.json")
    }
}

/// The input's path without `.json` and without its `-results` or `-aggregates` part, as the 2.x regular expression `(-aggregates|-results)?(-[^/]*)?\.json$` rewrote it.
fn output_stem(input: &str) -> String {
    let Some(stem) = input.strip_suffix(".json") else {
        return input.to_owned();
    };
    // The leftmost position where the rest of the name matches wins.
    let tail = |rest: &str| rest.is_empty() || (rest.starts_with('-') && !rest.contains('/'));
    for (at, _) in stem.char_indices() {
        let rest = &stem[at..];
        for marker in ["-aggregates", "-results"] {
            if let Some(after) = rest.strip_prefix(marker)
                && tail(after)
            {
                return format!("{}{after}", &stem[..at]);
            }
        }
        if rest.starts_with('-') && !rest.contains('/') {
            return stem.to_owned();
        }
    }
    stem.to_owned()
}

fn print_summary(log: &Log<'_>, summary: &EvaluationSummary) {
    log.subheader("Evaluation Summary");
    log.info(&format!("Total items: {}", summary.total));
    for (label, count) in [
        ("Passed", summary.passed),
        ("Failed", summary.failed),
        ("Inconclusive", summary.inconclusive),
    ] {
        if let Some(count) = count {
            log.info(&format!("{label}: {count}"));
        }
    }
    if let Some(rate) = summary.pass_rate {
        log.info(&format!("Pass rate: {}%", to_fixed(rate * 100.0, 1)));
    }
    if let Some(additional) = &summary.additional {
        log.info("Additional:");
        for (key, value) in additional {
            log.info(&format!("  {key}: {}", shown(Some(value), "null")));
        }
    }
}

async fn evaluate<V: HostValue>(
    host: &dyn CliHost<V>,
    log: &Log<'_>,
    options: &EvaluateOptions,
) -> HostResult<u8> {
    let input = &options.input;
    let kind = &options.evaluation_type;
    log.header("Evaluating Results");
    log.info(&format!("Reading aggregates from: {input}"));
    let data = read_json(host, input).await?;
    // Raw results keep the per-case observations that claims and comparisons are paired on; aggregates are derived from them.
    let raw = data
        .get("results")
        .filter(|results| results.as_array().is_some_and(|r| !r.is_empty()));
    let (aggregates, raw_results) = if let Some(results) = raw {
        let results: Vec<EvaluationResult> = typed(results)?;
        let aggregates = aggregate_results(&results, &AggregationPipelineOptions::default());
        log.info(&format!("Found {} raw results", results.len()));
        (aggregates, Some(results))
    } else if let Some(aggregates) = data.get("aggregates").filter(|a| a.is_array()) {
        let aggregates: Vec<AggregatedResult> = typed(aggregates)?;
        log.info(&format!("Found {} aggregated results", aggregates.len()));
        (aggregates, None)
    } else {
        return Err(HostError(
            "Invalid file: must contain a non-empty 'results' or an 'aggregates' array".to_owned(),
        ));
    };
    let config = if let Some(path) = options.config.as_ref().filter(|p| !p.is_empty()) {
        log.info(&format!("Loading evaluator config from: {path}"));
        read_json(host, path).await?
    } else {
        log.warn("No evaluator config provided - using default empty config");
        Value::Object(Map::new())
    };
    log.info(&format!("Evaluator type: {kind}"));
    log.subheader("Validating evaluator configuration...");
    let failed = |error: crate::evaluators::EvaluatorError| HostError(error.to_string());
    let prepared = prepare_evaluator(kind, &config).map_err(failed)?;
    for warning in &prepared.warnings {
        log.warn(&format!("  - {warning}"));
    }
    log.info("Configuration valid");
    log.subheader("Running evaluation...");
    let evaluator_input = EvaluatorInput {
        aggregates,
        raw_results,
        source: input.clone(),
    };
    let (output, summary) = prepared
        .run(&evaluator_input, host.platform().clock.as_ref())
        .map_err(failed)?;
    log.info(&format!("Evaluation complete: {}", output.evaluation_type));
    if options.verbose {
        print_summary(log, &summary);
    }

    // Never the input path, whatever it is called.
    let default_output = format!("{}-evaluation-{kind}", output_stem(input));
    let requested = options.output.as_ref().filter(|path| !path.is_empty());
    log.subheader("Writing output...");
    let format = options.format.as_deref();
    let (path, content) = if format == Some("latex") {
        let renderer = LatexRenderer::new(LatexRendererOptions::default());
        let value = serde_json::to_value(&output).map_err(|e| HostError(e.to_string()))?;
        let rendered = renderer
            .render_evaluation(&value)
            .map_err(|error| HostError(error.to_string()))?;
        (
            requested.cloned().unwrap_or(rendered.filename),
            rendered.content,
        )
    } else {
        let path = requested.cloned().unwrap_or(default_output);
        let path = if path.ends_with(".json") {
            path
        } else {
            format!("{path}.json")
        };
        // `markdown` has no renderer and gives compact JSON; an unknown format means the default.
        let compact = matches!(format, Some("json" | "markdown"));
        (path, json_text(&output, !compact)?)
    };
    // Unlike the other writers, `evaluate` does not create directories.
    write_file(host, &path, &content).await?;
    log.info(&format!("Output written to: {path}"));
    log.info("");
    log.info("Evaluation completed successfully!");
    Ok(0)
}
