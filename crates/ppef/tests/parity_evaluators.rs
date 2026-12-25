//! The evaluators, their configuration schemas and the perturbations against `ppef@2.0.3`.

mod parity_support;

use parity_support::{Case, error, replay_with, text};
use ppef::evaluators::{
    EvaluationContext, EvaluationOutput, EvaluationSummary, Evaluator, EvaluatorInput,
    EvaluatorRegistry, parse_claims_config, parse_custom_config, parse_evaluator_entry,
    parse_exploratory_config, parse_metrics_config, parse_robustness_config, prepare_evaluator,
};
use ppef::executor::platform::Clock;
use ppef::json;
use ppef::robustness::{PERTURBATIONS, PerturbationConfig, create_perturbation, get_perturbation};
use ppef::types::EvaluationCase;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::HashMap;

struct Fixed;

impl Clock for Fixed {
    fn epoch_ms(&self) -> f64 {
        0.0
    }
    fn monotonic_ms(&self) -> f64 {
        0.0
    }
}

/// `JSON.stringify` with every `timestamp` property left out, as the recorder wrote it.
fn stripped(mut value: Value) -> Value {
    fn strip(value: &mut Value) {
        match value {
            Value::Object(map) => {
                map.shift_remove("timestamp");
                map.values_mut().for_each(strip);
            }
            Value::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    strip(&mut value);
    Value::String(json::to_string(&value).unwrap())
}

fn run_output(output: &EvaluationOutput<Value>, summary: &EvaluationSummary) -> Value {
    json!({"output": output, "summary": summary})
}

fn evaluate(evaluator: &dyn Evaluator, config: &Value, data: &Value, source: &str) -> Value {
    let input = if evaluator.evaluation_type() == "robustness" {
        data.get("rawResults").cloned().unwrap_or_else(|| json!([]))
    } else {
        let mut context = data.clone();
        context["metadata"] = json!({"source": source});
        context
    };
    let outcome = evaluator
        .evaluate(config, &input, &Fixed)
        .and_then(|output| Ok((evaluator.summarize(&output)?, output)));
    match outcome {
        Ok((summary, output)) => stripped(run_output(&output, &summary)),
        Err(problem) => error(problem),
    }
}

fn prepared(kind: &str, config: &Value, data: &Value, source: &str) -> Value {
    let context: EvaluationContext = parity_support::from(data);
    let input = EvaluatorInput {
        aggregates: context.aggregates,
        raw_results: context.raw_results,
        source: source.to_owned(),
    };
    let outcome = prepare_evaluator(kind, config).and_then(|evaluator| {
        let (output, summary) = evaluator.run(&input, &Fixed)?;
        Ok(json!({"warnings": evaluator.warnings, "output": output, "summary": summary}))
    });
    match outcome {
        Ok(value) => stripped(value),
        Err(problem) => error(problem),
    }
}

fn parse(schema: &str, config: &Value) -> Value {
    let parsed = match schema {
        "claims" => parse_claims_config(config),
        "metrics" => parse_metrics_config(config),
        "robustness" => parse_robustness_config(config),
        "exploratory" => parse_exploratory_config(config),
        "custom" => parse_custom_config(config),
        "entry" => parse_evaluator_entry(config)
            .map(|entry| json!({"type": entry.evaluation_type, "config": entry.config})),
        other => panic!("unknown schema {other}"),
    };
    match parsed {
        Ok(value) => Value::String(json::to_string(&value).unwrap()),
        Err(problem) => error(problem),
    }
}

/// A perturbed case, compared as a value: TypeScript keeps the property order of the object it was given, which a typed case does not record.
fn same_case(case: &EvaluationCase) -> Value {
    serde_json::from_str(&json::to_string(case).unwrap()).unwrap()
}

/// The recorded string of an `apply` or `create` case, read back as a value.
fn read_expected(case: &Case) -> Value {
    match &case.expected {
        Value::String(text) if matches!(case.function.as_str(), "apply" | "create") => {
            serde_json::from_str(text).unwrap()
        }
        other => other.clone(),
    }
}

fn check(area: &str) {
    let registry = EvaluatorRegistry::with_built_ins();
    let datasets: RefCell<HashMap<String, Value>> = RefCell::default();
    replay_with(area, read_expected, |case: &Case| {
        let args = &case.args;
        let by_type = |kind: &str| registry.get(kind).unwrap().as_ref();
        let data = || datasets.borrow()[text(&args["data"])].clone();
        match case.function.as_str() {
            "dataset" => {
                datasets
                    .borrow_mut()
                    .insert(case.name.clone(), args["data"].clone());
                Value::Null
            }
            "validate" => {
                let result = by_type(text(&args["type"])).validate_config(&args["config"]);
                Value::String(json::to_string(&result).unwrap())
            }
            "evaluate" => evaluate(
                by_type(text(&args["type"])),
                &args["config"],
                &data(),
                text(&args["data"]),
            ),
            "prepared" => prepared(
                text(&args["type"]),
                &args["config"],
                &data(),
                text(&args["data"]),
            ),
            "parse" => parse(text(&args["schema"]), &args["config"]),
            "apply" => {
                let original: EvaluationCase = parity_support::from(&args["case"]);
                let perturbation = get_perturbation(text(&args["id"])).unwrap();
                same_case(&perturbation.apply(&original, args["seed"].as_f64()))
            }
            "create" => {
                let original: EvaluationCase = parity_support::from(&args["case"]);
                let config = PerturbationConfig {
                    kind: text(&args["type"]).to_owned(),
                    intensity: args["intensity"].as_f64().unwrap(),
                    seed: None,
                    params: None,
                };
                match create_perturbation(&config) {
                    Ok(perturbation) => same_case(&perturbation.apply(&original, Some(1.0))),
                    Err(problem) => error(problem),
                }
            }
            "catalogue" => Value::String(json::to_string(&PERTURBATIONS).unwrap()),
            "registry" => match args.get("type") {
                None => Value::String(json::to_string(&registry.types()).unwrap()),
                Some(kind) => match registry.get_or_error(text(kind)) {
                    Ok(_) => Value::Null,
                    Err(problem) => error(problem),
                },
            },
            other => panic!("unknown function {other}"),
        }
    });
}

#[test]
fn claims_match() {
    check("evaluators-claims");
}

#[test]
fn metrics_match() {
    check("evaluators-metrics");
}

#[test]
fn robustness_matches() {
    check("evaluators-robustness");
}

#[test]
fn exploratory_matches() {
    check("evaluators-exploratory");
}

#[test]
fn example_configurations_match() {
    check("evaluators-examples");
}

#[test]
fn perturbations_match() {
    check("evaluators-perturbations");
}

#[test]
fn configuration_schemas_match() {
    check("evaluators-schemas");
}
