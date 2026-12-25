mod executor_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use executor_support::*;
use futures::executor::block_on;
use futures::future::LocalBoxFuture;
use ppef::executor::shard::shard_runs;
use ppef::executor::{
    Definitions, ExecutionProgress, Executor, ExecutorError, PlannedRun, RunObserver,
};
use ppef::host::{CaseDefinition, HostError, HostResult, SutDefinition};
use ppef::types::EvaluationResult;
use serde_json::{Value, json};

#[derive(Default)]
struct Observer {
    fail_at: Option<u64>,
    calls: Cell<u64>,
    observed: RefCell<Vec<Value>>,
    progress: RefCell<Vec<Value>>,
}

impl RunObserver for Observer {
    fn on_result<'a>(&'a self, result: &'a EvaluationResult) -> LocalBoxFuture<'a, HostResult<()>> {
        Box::pin(async move {
            let call = self.calls.replace(self.calls.get() + 1);
            if self.fail_at == Some(call) {
                return Err(HostError("observer failed".to_owned()));
            }
            self.observed
                .borrow_mut()
                .push(Value::from(result.run.run_id.as_str()));
            Ok(())
        })
    }

    fn on_progress(&self, progress: &ExecutionProgress) {
        let mut value = serde_json::to_value(progress).unwrap();
        value.as_object_mut().unwrap().shift_remove("elapsedMs");
        self.progress.borrow_mut().push(value);
    }
}

fn definitions(args: &Value, received: &Received) -> Definitions<Value> {
    let suts = args["suts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|sut| {
            Rc::new(FakeSut {
                registration: serde_json::from_value(sut["registration"].clone()).unwrap(),
                behaviour: sut["behaviour"].clone(),
                received: Rc::clone(received),
            }) as Rc<dyn SutDefinition<Value>>
        })
        .collect();
    let cases = args["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|case| {
            Rc::new(FakeCase {
                case: serde_json::from_value(case["case"].clone()).unwrap(),
                resource: case["resource"].clone(),
                inputs: case["inputs"].clone(),
                load_delay: case["loadDelay"].as_u64(),
                load_error: case["loadError"].as_str().map(str::to_owned),
            }) as Rc<dyn CaseDefinition<Value>>
        })
        .collect();
    Definitions {
        suts,
        cases,
        metrics: Rc::new(NumericFields),
    }
}

/// A result without its provenance, and the names of the provenance fields it had.
fn strip(result: &EvaluationResult) -> Value {
    let mut value = serde_json::to_value(result).unwrap();
    let provenance = value
        .as_object_mut()
        .unwrap()
        .shift_remove("provenance")
        .unwrap();
    let keys: Vec<&String> = provenance.as_object().unwrap().keys().collect();
    json!({"result": value, "provenanceKeys": keys})
}

#[test]
fn execute_matches_the_recorded_runs() {
    for case in recorded("executor", "execute") {
        let name = case["name"].as_str().unwrap();
        let (args, expected) = (&case["args"], &case["expected"]);
        let received = Received::default();
        let definitions = definitions(args, &received);
        let executor = Executor::new(
            serde_json::from_value(args["config"].clone()).unwrap(),
            platform(),
        )
        .unwrap();
        let plan = executor.plan(&definitions.suts, &definitions.cases);
        assert_eq!(text(&plan), text(&expected["plan"]), "{name}: plan");
        let custom: Option<Vec<PlannedRun>> = args["planned"].as_array().map(|entries| {
            entries
                .iter()
                .map(|entry| {
                    let from = usize::try_from(entry["from"].as_u64().unwrap()).unwrap();
                    let mut run = serde_json::to_value(&plan[from]).unwrap();
                    run.as_object_mut()
                        .unwrap()
                        .extend(entry["set"].as_object().unwrap().clone());
                    serde_json::from_value(run).unwrap()
                })
                .collect()
        });
        let observer = Observer {
            fail_at: args["failResultAt"].as_u64(),
            ..Observer::default()
        };
        match block_on(executor.execute(&definitions, custom.as_deref(), &observer)) {
            Err(ExecutorError::Run(error)) => assert_eq!(error.0, expected["rejected"], "{name}"),
            Err(error) => panic!("{name}: {error}"),
            Ok(summary) => {
                assert_eq!(
                    expected["rejected"],
                    Value::Null,
                    "{name}: should have failed"
                );
                assert_eq!(summary.total_runs, expected["totalRuns"], "{name}");
                assert_eq!(
                    summary.successful_runs, expected["successfulRuns"],
                    "{name}"
                );
                assert_eq!(summary.failed_runs, expected["failedRuns"], "{name}");
                assert_eq!(text(&summary.errors), text(&expected["errors"]), "{name}");
                let results: Vec<Value> = summary.results.iter().map(strip).collect();
                assert_eq!(text(&results), text(&expected["results"]), "{name}");
                assert_eq!(
                    text(&*observer.observed.borrow()),
                    text(&expected["observed"]),
                    "{name}"
                );
                assert_eq!(
                    text(&*observer.progress.borrow()),
                    text(&expected["progress"]),
                    "{name}"
                );
                assert_eq!(
                    text(&*received.borrow()),
                    text(&expected["received"]),
                    "{name}"
                );
            }
        }
    }
}

#[test]
fn shards_match_the_recorded_batches() {
    for case in recorded("workers", "createBatches") {
        let runs: Vec<PlannedRun> = serde_json::from_value(case["args"]["runs"].clone()).unwrap();
        let workers = usize::try_from(case["args"]["workers"].as_u64().unwrap()).unwrap();
        let ids: Vec<Vec<String>> = shard_runs(&runs, workers)
            .into_iter()
            .map(|shard| shard.runs.into_iter().map(|run| run.run_id).collect())
            .collect();
        assert_eq!(text(&ids), text(&case["expected"]), "{}", case["name"]);
    }
}
