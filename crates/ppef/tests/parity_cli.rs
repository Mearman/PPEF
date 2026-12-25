//! The command line against the output of `ppef@2.0.3`, run in process with the string-length example implemented in Rust.
//!
//! Every deliberate difference from 2.0.3 is applied to the recorded expectation by name, so anything else that differs fails.

mod parity_support;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use futures::executor::block_on;
use futures::future::LocalBoxFuture;
use indexmap::IndexMap;
use parity_support::{Case, document};
use ppef::cli::{
    CliHost, Console, ModuleLoader, ModuleRequest, ShardRunner, WorkerJob, run_cli, run_worker,
};
use ppef::executor::SchemaCompiler;
use ppef::executor::binary::{NativeProcessRunner, ProcessRunner};
use ppef::executor::platform::Platform;
use ppef::executor::shard::{Shard, ShardResponse};
use ppef::executor::storage::{FileSystem, NativeFileSystem};
use ppef::host::{CaseDefinition, HostResult, MetricsExtractor, Sut, SutDefinition};
use ppef::schemas::{JsonSchemaCompiler, ppef_schema, ppef_schema_text};
use ppef::types::{EvaluationCase, SutRegistration};
use serde_json::{Map, Value, json};

struct Length {
    registration: SutRegistration,
    spread: bool,
}

struct LengthSut(bool);

impl Sut<Value> for LengthSut {
    fn run(&self, inputs: Value) -> LocalBoxFuture<'_, HostResult<Value>> {
        let text = inputs["text"].as_str().unwrap_or_default();
        // `[...text].length` counts code points and `text.length` UTF-16 units.
        let length = if self.0 {
            text.chars().count()
        } else {
            text.encode_utf16().count()
        };
        Box::pin(async move { Ok(json!({ "length": length })) })
    }
}

impl SutDefinition<Value> for Length {
    fn registration(&self) -> &SutRegistration {
        &self.registration
    }

    fn create(&self, _: Option<&Map<String, Value>>) -> HostResult<Box<dyn Sut<Value>>> {
        Ok(Box::new(LengthSut(self.spread)))
    }
}

struct Text {
    case: EvaluationCase,
    text: &'static str,
}

impl CaseDefinition<Value> for Text {
    fn case(&self) -> &EvaluationCase {
        &self.case
    }

    fn get_input(&self) -> LocalBoxFuture<'_, HostResult<Value>> {
        Box::pin(async move { Ok(json!({ "text": self.text })) })
    }

    fn get_inputs(&self) -> HostResult<Value> {
        Ok(json!({ "text": self.text }))
    }
}

struct LengthMetric;

impl MetricsExtractor<Value> for LengthMetric {
    fn extract(&self, result: &Value) -> HostResult<IndexMap<String, f64>> {
        Ok(IndexMap::from([(
            "length".to_owned(),
            result["length"].as_f64().unwrap_or(0.0),
        )]))
    }
}

/// The local filesystem seen from a working directory of the test's own.
struct Within(PathBuf);

impl Within {
    fn full(&self, path: &str) -> String {
        self.0.join(path).to_string_lossy().into_owned()
    }
}

impl FileSystem for Within {
    fn read_file<'a>(&'a self, path: &'a str) -> LocalBoxFuture<'a, HostResult<String>> {
        Box::pin(async move { NativeFileSystem.read_file(&self.full(path)).await })
    }

    fn write_file<'a>(
        &'a self,
        path: &'a str,
        content: &'a str,
    ) -> LocalBoxFuture<'a, HostResult<()>> {
        Box::pin(async move { NativeFileSystem.write_file(&self.full(path), content).await })
    }

    fn create_dir_all<'a>(&'a self, path: &'a str) -> LocalBoxFuture<'a, HostResult<()>> {
        Box::pin(async move { NativeFileSystem.create_dir_all(&self.full(path)).await })
    }

    fn remove_file<'a>(&'a self, path: &'a str) -> LocalBoxFuture<'a, HostResult<()>> {
        Box::pin(async move { NativeFileSystem.remove_file(&self.full(path)).await })
    }

    fn read_dir<'a>(&'a self, path: &'a str) -> LocalBoxFuture<'a, HostResult<Vec<String>>> {
        Box::pin(async move { NativeFileSystem.read_dir(&self.full(path)).await })
    }
}

#[derive(Clone)]
struct TestHost {
    directory: PathBuf,
    out: Arc<Mutex<String>>,
    err: Arc<Mutex<String>>,
}

impl TestHost {
    fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            out: Arc::default(),
            err: Arc::default(),
        }
    }
}

fn append(stream: &Mutex<String>, message: &str) {
    let mut stream = stream.lock().unwrap();
    stream.push_str(message);
    stream.push('\n');
}

impl Console for TestHost {
    fn out(&self, message: &str) {
        append(&self.out, message);
    }

    fn err(&self, message: &str) {
        append(&self.err, message);
    }
}

impl ModuleLoader<Value> for TestHost {
    fn load_sut<'a>(
        &'a self,
        request: &'a ModuleRequest,
        registration: &'a SutRegistration,
    ) -> LocalBoxFuture<'a, HostResult<Rc<dyn SutDefinition<Value>>>> {
        let spread = match request.module.as_str() {
            "./sut.mjs" => false,
            "./sut-spread.mjs" => true,
            other => panic!("no subject {other}"),
        };
        Box::pin(async move {
            Ok(Rc::new(Length {
                registration: registration.clone(),
                spread,
            }) as Rc<dyn SutDefinition<Value>>)
        })
    }

    fn load_case<'a>(
        &'a self,
        request: &'a ModuleRequest,
    ) -> LocalBoxFuture<'a, HostResult<Rc<dyn CaseDefinition<Value>>>> {
        let (id, class, title, text) = match request.module.as_str() {
            "./case.mjs" => ("hello-world", "basic", "Hello World", "hello world"),
            "./case-unicode.mjs" => ("unicode-emoji", "unicode", "Unicode Emoji", "hello 🌍🎉"),
            other => panic!("no case {other}"),
        };
        let case = EvaluationCase {
            case_id: id.to_owned(),
            case_class: Some(class.to_owned()),
            name: Some(title.to_owned()),
            version: Some("1.0.0".to_owned()),
            inputs: json!({ "text": text }),
            ..EvaluationCase::default()
        };
        Box::pin(async move { Ok(Rc::new(Text { case, text }) as Rc<dyn CaseDefinition<Value>>) })
    }

    fn load_metrics<'a>(
        &'a self,
        _: &'a ModuleRequest,
    ) -> LocalBoxFuture<'a, HostResult<Rc<dyn MetricsExtractor<Value>>>> {
        Box::pin(async { Ok(Rc::new(LengthMetric) as Rc<dyn MetricsExtractor<Value>>) })
    }
}

impl ShardRunner for TestHost {
    fn max_workers(&self) -> usize {
        4
    }

    fn run_shards<'a>(
        &'a self,
        job: &'a WorkerJob,
        shards: &'a [Shard],
    ) -> LocalBoxFuture<'a, HostResult<Vec<ShardResponse>>> {
        // A job must survive the journey to another process.
        let job: WorkerJob = serde_json::from_str(&serde_json::to_string(job).unwrap()).unwrap();
        let mut responses = Vec::new();
        for shard in shards {
            responses.push(std::thread::scope(|scope| {
                let (job, host) = (&job, self.clone());
                scope
                    .spawn(move || block_on(run_worker::<Value>(&host, job, shard)))
                    .join()
                    .unwrap()
            }));
        }
        Box::pin(async move { Ok(responses) })
    }
}

impl CliHost<Value> for TestHost {
    fn file_system(&self) -> Rc<dyn FileSystem> {
        Rc::new(Within(self.directory.clone()))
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
        for part in std::path::Path::new(path).components() {
            if part != std::path::Component::CurDir {
                full.push(part);
            }
        }
        full.to_string_lossy().into_owned()
    }

    fn parent(&self, path: &str) -> String {
        std::path::Path::new(path)
            .parent()
            .map(|parent| parent.to_string_lossy().into_owned())
            .filter(|parent| !parent.is_empty())
            .unwrap_or_else(|| ".".to_owned())
    }
}

fn scratch(name: &str) -> PathBuf {
    let safe: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let directory = std::env::temp_dir().join(format!("ppef-cli-{}-{safe}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    directory.canonicalize().unwrap()
}

/// What a command left behind: its status, its streams and the files it wrote.
#[derive(Debug, Default, Clone, PartialEq)]
struct Outcome {
    exit: i64,
    stdout: String,
    stderr: String,
    files: IndexMap<String, String>,
}

/// Replace each `YYYY-MM-DDTHH-MM-SS` of an output file name.
fn without_stamps(text: &str) -> String {
    let shape = b"0000-00-00T00-00-00";
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let stamped = bytes.get(at..at + shape.len()).is_some_and(|window| {
            window.iter().zip(shape).all(|(b, s)| match s {
                b'0' => b.is_ascii_digit(),
                _ => b == s,
            })
        });
        if stamped {
            out.extend_from_slice(b"<TS>");
            at += shape.len();
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

/// Remove what differs from one execution to the next. A metric may share a name with a provenance field, so those are removed only from `provenance`.
fn scrub_json(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.shift_remove("timestamp");
            if let Some(Value::Object(provenance)) = map.get_mut("provenance") {
                for key in [
                    "executionTimeMs",
                    "peakMemoryBytes",
                    "finalMemoryBytes",
                    "runtime",
                    "gitCommit",
                    "dirty",
                ] {
                    provenance.shift_remove(key);
                }
            }
            map.values_mut().for_each(scrub_json);
        }
        Value::Array(items) => items.iter_mut().for_each(scrub_json),
        Value::String(text) => *text = without_stamps(text),
        _ => {}
    }
}

/// Remove every value of `keys` from a JSON file's content.
fn without_keys(content: &str, keys: &[&str]) -> String {
    fn remove(value: &mut Value, keys: &[&str]) {
        match value {
            Value::Object(map) => {
                for key in keys {
                    map.shift_remove(*key);
                }
                map.values_mut().for_each(|entry| remove(entry, keys));
            }
            Value::Array(items) => items.iter_mut().for_each(|item| remove(item, keys)),
            _ => {}
        }
    }
    let (layout, body) = content.split_once('\n').unwrap();
    let mut value: Value = serde_json::from_str(body).unwrap();
    remove(&mut value, keys);
    format!("{layout}\n{value:#}")
}

/// A file's content with its volatile parts removed; JSON keeps its key order and whether it was indented.
fn normal_file(content: &str) -> String {
    match serde_json::from_str::<Value>(content) {
        Ok(mut value) => {
            scrub_json(&mut value);
            let layout = if content.contains('\n') {
                "pretty"
            } else {
                "compact"
            };
            format!(
                "{layout}\n{}",
                ppef::json::to_string_pretty(&value, "  ").unwrap()
            )
        }
        Err(_) => content.to_owned(),
    }
}

/// Lines only the 2.x worker pool printed, and git's complaints in a directory without a repository.
const NOISE: &[&str] = &[
    "WorkerThreadsExecutor:",
    "Checkpoint directory:",
    "Batch ",
    "  First run:",
    "Worker entry path:",
    "Worker 0 completed",
    "All workers completed",
    "fatal: not a git repository",
];

/// `text` with the run's directory replaced by `<DIR>`.
fn without_directory(text: &str, directory: &str) -> String {
    text.replace(&directory.replace('\\', "\\\\"), "<DIR>")
        .replace(directory, "<DIR>")
}

/// A printed or listed path with `/` separators, as the recordings have them. 2.0.3 also used the platform's own.
fn portable(text: String) -> String {
    if cfg!(windows) {
        text.replace('\\', "/")
    } else {
        text
    }
}

/// [`portable`] for paths inside JSON text, where a separator is escaped and a lone backslash is not one.
fn portable_json(text: String) -> String {
    if cfg!(windows) {
        text.replace("\\\\", "/")
    } else {
        text
    }
}

fn normal(mut outcome: Outcome, directory: &str) -> Outcome {
    let stream = |text: &str| {
        let lines: Vec<String> = portable(without_directory(text, directory))
            .split('\n')
            .filter(|line| !NOISE.iter().any(|noise| line.starts_with(noise)))
            .map(|line| {
                if line.starts_with("Elapsed time: ") {
                    "Elapsed time: <T>".to_owned()
                } else {
                    without_stamps(line)
                }
            })
            .collect();
        lines.join("\n")
    };
    outcome.stdout = stream(&outcome.stdout);
    outcome.stderr = stream(&outcome.stderr);
    outcome.files = outcome
        .files
        .iter()
        .map(|(path, content)| {
            (
                portable(without_stamps(path)),
                normal_file(&portable_json(without_directory(content, directory))),
            )
        })
        .collect();
    outcome.files.sort_keys();
    outcome
}

fn inputs() -> IndexMap<String, String> {
    document("fixtures/recorded/cli-inputs.json")["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|case| {
            (
                case["name"].as_str().unwrap().to_owned(),
                case["expected"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn walk(root: &std::path::Path, directory: &std::path::Path, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            walk(root, &path, found);
        } else {
            // With `/`, so that an input file is recognised by the name the case gave it.
            let relative = path.strip_prefix(root).unwrap().to_string_lossy();
            found.push(portable(relative.into_owned()));
        }
    }
}

fn execute(case: &Case, shared: &IndexMap<String, String>) -> (Outcome, PathBuf) {
    let directory = scratch(&case.name);
    let mut given = IndexMap::new();
    for (path, content) in case.args["files"].as_object().unwrap() {
        let content = content.as_str().map_or_else(
            || shared[content["$shared"].as_str().unwrap()].clone(),
            str::to_owned,
        );
        let full = directory.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, &content).unwrap();
        given.insert(path.clone(), content);
    }
    let args: Vec<String> = parity_support::from(&case.args["argv"]);
    let host = TestHost::new(directory.clone());
    let exit = block_on(run_cli::<Value>(&args, &host));
    let mut paths = Vec::new();
    walk(&directory, &directory, &mut paths);
    let files = paths
        .into_iter()
        .filter_map(|path| {
            let content = std::fs::read_to_string(directory.join(&path)).unwrap();
            (given.get(&path) != Some(&content)).then_some((path, content))
        })
        .collect();
    let outcome = Outcome {
        exit: i64::from(exit),
        stdout: host.out.lock().unwrap().clone(),
        stderr: host.err.lock().unwrap().clone(),
        files,
    };
    (outcome, directory)
}

/// Keep standard output up to its first `Error: `, for errors whose text comes from the operating system or a parser.
fn error_prefix(outcome: &mut Outcome) {
    if let Some(at) = outcome.stdout.find("Error: ") {
        outcome.stdout.truncate(at + "Error: ".len());
    }
}

/// Apply the deliberate differences from 2.0.3 to what it recorded, and to what was observed where the text cannot match.
fn diverge(name: &str, want: &mut Outcome, got: &mut Outcome) {
    let schema_command = "\n  schema [options]                    Print the JSON Schema of the input and\n                                      output files\n";
    if name.starts_with("usage") && want.stdout.starts_with("Usage: ppef [options]") {
        // The `schema` command is new.
        want.stdout = format!(
            "{}{schema_command}",
            want.stdout.trim_end_matches('\n').to_owned()
        );
    }
    match name {
        // 2.0.3 printed a version it had stopped updating.
        "usage --version" | "usage -V" => {
            want.stdout = format!("{}\n", env!("CARGO_PKG_VERSION"));
        }
        // 2.0.3 exited without saying why.
        "evaluate bad type" => want.stderr = "error: Invalid evaluation type: bogus\n".to_owned(),
        // 2.0.3 printed an empty list: its definitions had no `id`.
        "run dry run" => {
            want.stdout = want
                .stdout
                .replace("SUTs: , ", "SUTs: builtin-length, spread-length");
        }
        // 2.0.3 planned one repetition whatever the configuration said.
        "plan minimal" => {
            want.stdout = want
                .stdout
                .replace("Total planned runs: 1", "Total planned runs: 3")
                .replace("basic: 1 runs", "basic: 3 runs");
        }
        "plan two suts" | "plan schemas" => {
            want.stdout = want
                .stdout
                .replace("Total planned runs: 4", "Total planned runs: 20")
                .replace(": 1 runs", ": 5 runs");
        }
        // `--no-aggregate` had no effect in 2.0.3.
        "run no aggregate" => {
            want.files.retain(|path, _| !path.contains("-aggregates-"));
            let from = want.stdout.find("--- Aggregating results...").unwrap();
            let to = want.stdout.find("\nExperiment completed").unwrap();
            want.stdout.replace_range(from..to, "");
        }
        // Zod and `jsonschema` accept different keywords and word compilation errors differently.
        "validate schema does not compile" => {
            for location in ["schemas.input: ", "schemas.output: ", "outputSchema: "] {
                assert!(got.stdout.contains(location), "{}", got.stdout);
            }
            for outcome in [want, got] {
                let end = "  Aggregate: true\n";
                let at = outcome.stdout.find(end).unwrap() + end.len();
                outcome.stdout.truncate(at);
            }
        }
        "validate invalid json"
        | "usage help"
        | "validate missing file"
        | "aggregate missing"
        | "evaluate missing output dir" => {
            error_prefix(want);
            error_prefix(got);
        }
        // 2.0.3 ignored a required name that `properties` did not also list; JSON Schema does not.
        "run output schema violation" => {
            let missing =
                "failed: other: Invalid input: expected a value, received undefined; length:";
            for content in want.files.values_mut() {
                *content = content.replace("failed: length:", missing);
            }
        }
        // 2.0.3 workers ignored the metrics extractor, so their results had no metrics.
        "run workers" | "run bare form" | "run sut config workers" => {
            assert!(
                got.stdout.contains("  length: mean=11.00, std=0.00"),
                "{}",
                got.stdout
            );
            // They also lost each subject's configuration.
            let configured = name == "run sut config workers";
            if configured {
                assert!(
                    got.files
                        .values()
                        .any(|content| content.contains("\"limit\": 3"))
                );
            }
            let mut derived = vec!["metrics", "metricCoverage", "comparisons"];
            if configured {
                derived.push("config");
            }
            for outcome in [want, got] {
                outcome.stdout = outcome
                    .stdout
                    .replace("\n  length: mean=11.00, std=0.00", "");
                for content in outcome.files.values_mut() {
                    *content = without_keys(content, &derived);
                }
            }
        }
        // 2.0.3 wrote the aggregates over the results when the name had no `-results-` in it.
        "aggregate overwrites input" => {
            want.stdout = want.stdout.replace(
                "Aggregates written to: data.json",
                "Aggregates written to: data-aggregates.json",
            );
            let written = want.files.shift_remove("data.json").unwrap();
            want.files
                .insert("data-aggregates.json".to_owned(), written);
        }
        // `ppef run` ignored `output.format`, because the flag it did not get had a default.
        "run configured format" => {
            for content in want.files.values_mut() {
                *content = content.replacen("pretty\n", "compact\n", 1);
            }
        }
        // 2.0.3 planned binary subjects as modules, and one repetition whatever the configuration said.
        "plan binary sut" => {
            assert_eq!(got.exit, 0, "{}", got.stdout);
            assert!(
                got.stdout.contains("Total planned runs: 3"),
                "{}",
                got.stdout
            );
            *want = got.clone();
        }
        _ => {}
    }
}

/// The first line at which two outcomes differ.
fn difference(want: &Outcome, got: &Outcome) -> String {
    let flat = |outcome: &Outcome| format!("{outcome:#?}").replace("\\n", "\n");
    let (want, got) = (flat(want), flat(got));
    let same = want
        .lines()
        .zip(got.lines())
        .take_while(|(a, b)| a == b)
        .count();
    let near = |text: &str| {
        text.lines()
            .skip(same.saturating_sub(2))
            .take(8)
            .collect::<Vec<_>>()
            .join("\n")
    };
    format!("--- expected\n{}\n--- actual\n{}", near(&want), near(&got))
}

#[test]
fn commands_match_2_0_3() {
    let shared = inputs();
    let fixtures = document("fixtures/recorded/cli-commands.json");
    let cases: Vec<Case> = parity_support::from(&fixtures["cases"]);
    assert!(!cases.is_empty());
    let mut failures = Vec::new();
    for case in &cases {
        let mut want = Outcome {
            exit: case.expected["exit"].as_i64().unwrap(),
            stdout: case.expected["stdout"].as_str().unwrap().to_owned(),
            stderr: case.expected["stderr"].as_str().unwrap().to_owned(),
            files: parity_support::from(&case.expected["files"]),
        };
        let (got, directory) = execute(case, &shared);
        let mut got = normal(got, directory.to_str().unwrap());
        want = normal(want, "<DIR>");
        diverge(&case.name, &mut want, &mut got);
        if want != got {
            failures.push(format!("{}\n{}", case.name, difference(&want, &got)));
        }
        std::fs::remove_dir_all(directory).unwrap();
    }
    assert!(
        failures.is_empty(),
        "{} of {} cases differ:\n{}",
        failures.len(),
        cases.len(),
        failures
            .iter()
            .take(5)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn committed_schema_is_current() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../ppef.schema.json");
    assert_eq!(
        std::fs::read_to_string(path).unwrap(),
        ppef_schema_text(),
        "regenerate it with: cargo run -p ppef -- schema -o ppef.schema.json"
    );
}

#[test]
fn schema_keeps_the_2_0_3_shape_and_verdicts() {
    let old = document("fixtures/recorded/cli-schema-2.0.3.json")["cases"][0]["expected"].clone();
    let new = ppef_schema();
    let names = |schema: &Value, at: &str| -> Vec<String> {
        let mut names: Vec<String> = schema[at].as_object().unwrap().keys().cloned().collect();
        names.sort();
        names
    };
    let top =
        |schema: &Value| -> Vec<String> { schema.as_object().unwrap().keys().cloned().collect() };
    assert_eq!(top(&new), top(&old));
    assert_eq!(names(&new, "$defs"), names(&old, "$defs"));
    assert_eq!(names(&new, "properties"), names(&old, "properties"));

    // Both accept or both refuse every recorded configuration.
    let compile = |schema: &Value| JsonSchemaCompiler.compile(schema).unwrap();
    let (old, new) = (compile(&old), compile(&new));
    let fixtures = document("fixtures/recorded/cli-commands.json");
    let mut disagreements = Vec::new();
    for case in fixtures["cases"].as_array().unwrap() {
        let config = case["args"]["files"]["c.json"].as_str();
        let Some(config) = config.and_then(|c| serde_json::from_str::<Value>(c).ok()) else {
            continue;
        };
        let (was, is) = (old.validate(&config), new.validate(&config));
        if was.is_empty() != is.is_empty() {
            disagreements.push(format!("{}: was {was:?}, is {is:?}", case["name"]));
        }
    }
    assert!(disagreements.is_empty(), "{}", disagreements.join("\n"));
}

#[test]
fn written_files_satisfy_their_definitions() {
    let shared = inputs();
    let fixtures = document("fixtures/recorded/cli-commands.json");
    let cases: Vec<Case> = parity_support::from(&fixtures["cases"]);
    let schema = ppef_schema();
    let validator = |name: &str| JsonSchemaCompiler.compile(&schema["$defs"][name]).unwrap();
    let old = document("fixtures/recorded/cli-schema-2.0.3.json")["cases"][0]["expected"].clone();
    let case = cases.iter().find(|c| c.name == "run evaluators").unwrap();
    let (outcome, directory) = execute(case, &shared);
    let mut checked = 0;
    for (path, content) in &outcome.files {
        let value: Value = serde_json::from_str(content).unwrap();
        let (name, value) = if path.contains("-results-") {
            ("ResultBatch", value)
        } else if path.contains("-aggregates-") {
            ("AggregationOutput", value)
        } else if path.contains("-evaluation-claims-") {
            ("ClaimEvaluationSummary", value["data"].clone())
        } else {
            ("ExploratoryEvaluationSummary", value["data"].clone())
        };
        let errors = validator(name).validate(&value);
        assert!(errors.is_empty(), "{name}: {errors:?}");
        let published = JsonSchemaCompiler.compile(&old["$defs"][name]).unwrap();
        // 2.0.3 wrote `count` in a results file although its own definition refused it.
        let mut as_published = value.clone();
        if name == "ResultBatch" {
            as_published.as_object_mut().unwrap().shift_remove("count");
        }
        let errors = published.validate(&as_published);
        assert!(errors.is_empty(), "2.0.3 {name}: {errors:?}");

        // The definition refuses a document missing a required field or holding the wrong type.
        let required = schema["$defs"][name]["required"][0].as_str().unwrap();
        let mut missing = value.clone();
        missing.as_object_mut().unwrap().shift_remove(required);
        assert!(!validator(name).validate(&missing).is_empty(), "{name}");
        let mut mistyped = value.clone();
        mistyped[required] = json!(true);
        assert!(!validator(name).validate(&mistyped).is_empty(), "{name}");
        checked += 1;
    }
    assert_eq!(checked, 4);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn evaluator_definitions_keep_the_2_0_3_verdicts() {
    let old = document("fixtures/recorded/cli-schema-2.0.3.json")["cases"][0]["expected"].clone();
    let new = ppef_schema();
    let fixtures = document("fixtures/recorded/evaluators-schemas.json");
    let mut checked = 0;
    let mut disagreements = Vec::new();
    for (kind, name) in [
        ("claims", "ClaimsEvaluatorConfig"),
        ("metrics", "MetricsEvaluatorConfig"),
        ("robustness", "RobustnessEvaluatorConfig"),
        ("exploratory", "ExploratoryEvaluatorConfig"),
        ("custom", "CustomEvaluatorConfig"),
    ] {
        let compile = |schema: &Value| JsonSchemaCompiler.compile(&schema["$defs"][name]).unwrap();
        let (old, new) = (compile(&old), compile(&new));
        for case in fixtures["cases"].as_array().unwrap() {
            if case["args"]["schema"] != kind {
                continue;
            }
            let config = &case["args"]["config"];
            let (was, is) = (old.validate(config), new.validate(config));
            checked += 1;
            if was.is_empty() != is.is_empty() {
                disagreements.push(format!("{}: {config} was {was:?}, is {is:?}", case["name"]));
            }
        }
    }
    assert!(checked > 0);
    assert!(
        disagreements.is_empty(),
        "{} of {checked}:\n{}",
        disagreements.len(),
        disagreements
            .iter()
            .take(8)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// The native binary with a program as the subject and JSON files for the case and metrics, run on its own worker threads.
#[cfg(unix)]
#[test]
fn native_binary_runs_data_definitions() {
    let directory = scratch("native-binary");
    let write = |name: &str, value: Value| {
        std::fs::write(directory.join(name), value.to_string()).unwrap();
    };
    let config = |metrics: &str| {
        json!({
            "experiment": {"name": "echo"},
            "executor": {"repetitions": 2},
            "suts": [{
                "id": "cat", "module": "unused", "exportName": "unused",
                "type": "binary", "binaryCommand": "cat",
                "registration": {"name": "cat", "version": "1", "role": "primary"},
            }],
            "cases": [{"id": "three", "module": "./case.json", "exportName": "three"}],
            "metricsExtractor": {"module": metrics, "exportName": "count"},
            "output": {"path": "out"},
        })
    };
    write("config.json", config("./metrics.json"));
    write("script.json", config("./metrics.mjs"));
    write(
        "case.json",
        json!({"three": {"case": {"caseId": "three", "inputs": {"n": 3}}}}),
    );
    write("metrics.json", json!({"count": {"n": "/n"}}));
    let ppef = |config: &str| {
        std::process::Command::new(env!("CARGO_BIN_EXE_ppef"))
            .arg(config)
            .current_dir(&directory)
            .output()
            .unwrap()
    };

    let output = ppef("config.json");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}");
    assert!(stdout.contains("Successful: 2\n"), "{stdout}");
    assert!(stdout.contains("  n: mean=3.00, std=0.00\n"), "{stdout}");

    let output = ppef("script.json");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(1));
    assert!(
        stdout.contains("Error: Failed to load module from ./metrics.mjs: the native ppef binary cannot load JavaScript modules; use the npm package"),
        "{stdout}"
    );
    std::fs::remove_dir_all(directory).unwrap();
}
