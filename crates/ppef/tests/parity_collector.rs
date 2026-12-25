mod parity_support;

use parity_support::{Case, error, from, replay, text};
use ppef::collector::*;
use ppef::json::to_string;
use ppef::types::{EvaluationResult, ResultBatch};
use serde_json::{Value, json};

fn loaded(args: &Value) -> ResultCollector {
    let mut collector = ResultCollector::new();
    collector
        .record_batch(from::<Vec<EvaluationResult>>(&args["results"]))
        .unwrap();
    collector
}

fn run_ids<'a>(results: impl IntoIterator<Item = &'a EvaluationResult>) -> Value {
    results
        .into_iter()
        .map(|r| r.run.run_id.clone())
        .collect::<Vec<_>>()
        .into()
}

fn observe(collector: &ResultCollector) -> Value {
    json!({
        "count": collector.count(),
        "isEmpty": collector.is_empty(),
        "ids": run_ids(collector.get_all()),
    })
}

fn with_error(outcome: Result<(), CollectorError>, collector: &ResultCollector) -> Value {
    let mut observed = observe(collector);
    observed["error"] = outcome.err().map(|e| e.to_string()).into();
    observed
}

fn filter(value: &Value) -> ResultFilter {
    let field = |key: &str| value.get(key).map(|v| text(v).to_owned());
    ResultFilter {
        sut: field("sut"),
        sut_role: value.get("sutRole").map(from),
        case_id: field("caseId"),
        case_class: field("caseClass"),
        valid: value.get("valid").map(from),
        has_metric: field("hasMetric"),
        predicate: value.get("predicate").map(|_| {
            let keep: ResultPredicate =
                Box::new(|r| r.metrics.numeric.get("time").is_some_and(|t| *t > 150.0));
            keep
        }),
    }
}

fn run(case: &Case) -> Value {
    let args = &case.args;
    let value = || text(&args["value"]);
    let metric = || text(&args["metric"]);
    match case.function.as_str() {
        "validateResult" => json!(validate_result(&args["input"])),
        "validateCase" => json!(validate_case(&args["input"])),
        "validateSutRegistration" => json!(validate_sut_registration(&args["input"])),
        "validate" => json!(ResultCollector::new().validate(&from(&args["result"]))),
        "record" => {
            let mut collector = ResultCollector::new();
            match collector.record(from(&args["result"])) {
                Ok(()) => collector.count().into(),
                Err(e) => error(e),
            }
        }
        "query" => run_ids(loaded(args).query(&filter(&args["filter"]))),
        "getBySut" => run_ids(loaded(args).get_by_sut(value())),
        "getByCaseClass" => run_ids(loaded(args).get_by_case_class(value())),
        "extractMetric" => to_string(&loaded(args).extract_metric(metric()))
            .unwrap()
            .into(),
        "getMetricValues" => {
            json!(loaded(args).get_metric_values(text(&args["sut"]), metric()))
        }
        "uniques" => {
            let collector = loaded(args);
            let mut observed = observe(&collector);
            observed["suts"] = json!(collector.get_unique_suts());
            observed["caseClasses"] = json!(collector.get_unique_case_classes());
            observed["metrics"] = json!(collector.get_unique_metrics());
            observed
        }
        "clear" => {
            let mut collector = loaded(args);
            collector.clear();
            collector.clear();
            observe(&collector)
        }
        "serialize" => {
            let batch = loaded(args).serialize("T".to_owned(), from(&args["metadata"]));
            to_string(&batch).unwrap().into()
        }
        "load" => {
            let mut collector = loaded(args);
            let batch = ResultBatch {
                version: "1.0.0".to_owned(),
                timestamp: "T".to_owned(),
                results: from(&args["batch"]),
                metadata: None,
            };
            let outcome = collector.load(batch, from(&args["append"]));
            with_error(outcome, &collector)
        }
        "recordBatch" => {
            let mut collector = ResultCollector::new();
            let outcome = collector.record_batch(from::<Vec<EvaluationResult>>(&args["batch"]));
            with_error(outcome, &collector)
        }
        other => panic!("unknown function {other}"),
    }
}

#[test]
fn recorded_collector_cases() {
    replay("collector", run);
}

#[test]
fn the_global_collector_starts_usable() {
    let collector = RESULT_COLLECTOR.lock().unwrap();
    assert!(collector.is_empty());
}
