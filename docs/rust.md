# Rust

PPEF as a library: subjects, cases, metrics and evaluators are ordinary Rust types. `cargo xtask crate smoke` installs the packaged crate and runs the program on this page.

```sh
cargo add ppef futures indexmap serde_json
```

`Cargo.toml`:

```toml file=Cargo.toml
[package]
name = "consumer"
version = "0.0.0"
edition = "2024"
publish = false

[dependencies]
ppef = "3"
futures = { version = "0.3", features = ["executor"] }
indexmap = "2"
serde_json = "1"
```

`src/main.rs` compares two ways of summing, decides a claim about them, and adds an evaluator of its own:

```rust file=src/main.rs
use std::rc::Rc;

use futures::executor::block_on;
use futures::future::{FutureExt, LocalBoxFuture};
use indexmap::IndexMap;
use ppef::evaluators::{
    EvaluationOutput, EvaluationSummary, Evaluator, EvaluatorError, EvaluatorInput,
    ValidationResult, prepare_evaluator,
};
use ppef::executor::platform::{Clock, Platform};
use ppef::executor::{Definitions, Executor, ExecutorConfig};
use ppef::host::{CaseDefinition, HostResult, MetricsExtractor, Sut, SutDefinition};
use ppef::registry::FnSutDefinition;
use ppef::types::{EvaluationCase, SutRegistration, SutRole};
use serde_json::{Value, json};

/// Sums `1..=n` one term at a time, or in one step, and reports the work done.
struct Sum {
    by_formula: bool,
}

impl Sut<Value> for Sum {
    fn run(&self, inputs: Value) -> LocalBoxFuture<'_, HostResult<Value>> {
        let n = inputs["input"].as_u64().unwrap_or(0);
        let (sum, steps) = if self.by_formula {
            (n * (n + 1) / 2, 1)
        } else {
            ((1..=n).sum(), n)
        };
        async move { Ok(json!({ "sum": sum, "steps": steps })) }.boxed_local()
    }
}

struct Size {
    case: EvaluationCase,
    n: u64,
}

impl CaseDefinition<Value> for Size {
    fn case(&self) -> &EvaluationCase {
        &self.case
    }

    fn get_input(&self) -> LocalBoxFuture<'_, HostResult<Value>> {
        async move { Ok(json!(self.n)) }.boxed_local()
    }

    fn get_inputs(&self) -> HostResult<Value> {
        Ok(json!({}))
    }
}

struct Steps;

impl MetricsExtractor<Value> for Steps {
    fn extract(&self, result: &Value) -> HostResult<IndexMap<String, f64>> {
        let steps = result["steps"].as_f64().unwrap_or(f64::NAN);
        Ok(IndexMap::from([("steps".to_owned(), steps)]))
    }
}

/// An evaluator of your own: how many runs there were.
struct RunCount;

impl Evaluator for RunCount {
    fn evaluation_type(&self) -> &str {
        "run-count"
    }

    fn validate_config(&self, _: &Value) -> ValidationResult {
        ValidationResult {
            valid: true,
            errors: None,
            warnings: None,
        }
    }

    fn evaluate(
        &self,
        _: &Value,
        input: &Value,
        clock: &dyn Clock,
    ) -> Result<EvaluationOutput<Value>, EvaluatorError> {
        Ok(EvaluationOutput {
            evaluation_type: self.evaluation_type().to_owned(),
            version: "1.0.0".to_owned(),
            timestamp: clock.timestamp(),
            data: json!({ "runs": input.as_array().map_or(0, Vec::len) }),
            metadata: None,
        })
    }

    fn summarize(
        &self,
        output: &EvaluationOutput<Value>,
    ) -> Result<EvaluationSummary, EvaluatorError> {
        Ok(EvaluationSummary {
            total: output.data["runs"].as_u64().unwrap_or(0) as usize,
            ..EvaluationSummary::default()
        })
    }
}

fn subject(id: &str, role: SutRole, by_formula: bool) -> Rc<dyn SutDefinition<Value>> {
    let registration = SutRegistration {
        id: id.to_owned(),
        name: id.to_owned(),
        version: "1.0.0".to_owned(),
        role,
        config: Default::default(),
        tags: Vec::new(),
        description: None,
    };
    Rc::new(FnSutDefinition::new(registration, move |_| {
        Ok(Box::new(Sum { by_formula }))
    }))
}

fn main() {
    let cases = [10, 20, 30, 40, 50]
        .into_iter()
        .map(|n| {
            Rc::new(Size {
                case: EvaluationCase {
                    case_id: format!("n-{n}"),
                    ..EvaluationCase::default()
                },
                n,
            }) as Rc<dyn CaseDefinition<Value>>
        })
        .collect();
    let definitions = Definitions {
        suts: vec![
            subject("formula", SutRole::Primary, true),
            subject("loop", SutRole::Baseline, false),
        ],
        cases,
        metrics: Rc::new(Steps),
    };

    let platform = Platform::native();
    let clock = platform.clock.clone();
    let executor = Executor::new(ExecutorConfig::default(), platform).expect("configuration");
    let summary = block_on(executor.execute(&definitions, None, &())).expect("execution");
    assert_eq!(summary.failed_runs, 0);

    let claims = prepare_evaluator(
        "claims",
        &json!({ "claims": [{
            "claimId": "C001",
            "description": "The formula takes fewer steps than the loop",
            "sut": "formula",
            "baseline": "loop",
            "metric": "steps",
            "direction": "less",
            "scope": "global"
        }] }),
    )
    .expect("claims");
    let input = EvaluatorInput {
        raw_results: Some(summary.results.clone()),
        ..EvaluatorInput::default()
    };
    let (_, decided) = claims.run(&input, clock.as_ref()).expect("evaluation");
    assert_eq!(decided.passed, Some(1));

    let results = serde_json::to_value(&summary.results).expect("results");
    let count = RunCount
        .evaluate(&Value::Null, &results, clock.as_ref())
        .expect("evaluation");
    println!("{} runs, claim satisfied", count.data["runs"]);
}
```
