mod parity_support;

use parity_support::{Case, decode, decode_all, document, from, num, replay, text};
use ppef::aggregation::*;
use ppef::json::to_string;
use ppef::types::EvaluationResult;
use serde_json::{Value, json};

fn results(value: &Value) -> Vec<EvaluationResult> {
    from(value)
}

fn options(value: &Value) -> AggregationPipelineOptions {
    let mut options = AggregationPipelineOptions::default();
    if let Some(flag) = value.get("groupByCaseClass") {
        options.group_by_case_class = from(flag);
    }
    if let Some(flag) = value.get("computeComparisons") {
        options.compute_comparisons = from(flag);
    }
    options.primary_sut = value.get("primarySut").map(from);
    options.baseline_suts = value.get("baselineSuts").map(from);
    options.metrics = value.get("metrics").map(from);
    options
}

fn stringified<T: serde::Serialize>(value: &T) -> Value {
    to_string(value).unwrap().into()
}

fn run(case: &Case) -> Value {
    let args = &case.args;
    let metric = || text(&args["metric"]);
    match case.function.as_str() {
        "computeSummaryStats" => stringified(&compute_summary_stats(&decode_all(&args["values"]))),
        "computeSpeedup" => num(compute_speedup(
            decode(&args["baseline"]),
            decode(&args["treatment"]),
        )),
        "computeMaxSpeedup" => {
            let pairs: Vec<(f64, f64)> = args["pairs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|pair| (decode(&pair[0]), decode(&pair[1])))
                .collect();
            num(compute_max_speedup(&pairs))
        }
        "computeComparison" => stringified(&compute_comparison(
            &results(&args["primary"]),
            &results(&args["baseline"]),
            metric(),
        )),
        "valuesByCase" => stringified(
            &values_by_case(&results(&args["runs"]), metric())
                .into_iter()
                .collect::<Vec<_>>(),
        ),
        "inCaseOrder" => stringified(&in_case_order(
            &values_by_case(&results(&args["runs"]), metric()),
            None,
        )),
        "metricValue" => stringified(
            &results(&args["runs"])
                .iter()
                .map(|result| metric_value(result, metric()))
                .collect::<Vec<_>>(),
        ),
        "computeRankings" => stringified(&compute_rankings(
            &results(&args["results"]),
            metric(),
            from(&args["ascending"]),
        )),
        "aggregateResults" => stringified(&aggregate_results(
            &results(&args["results"]),
            &options(&args["options"]),
        )),
        "createAggregationOutput" => {
            let results = results(&args["results"]);
            let aggregates = aggregate_results(&results, &options(&args["options"]));
            let output = create_aggregation_output(aggregates, &results, "T".to_owned());
            stringified(&output)
        }
        other => panic!("unknown function {other}"),
    }
}

#[test]
fn recorded_aggregation_cases() {
    replay("aggregation", run);
}

#[test]
fn aggregation_conformance_vectors() {
    let document = document("spec/conformance/aggregation-vectors.json");
    let vectors = document["vectors"].as_array().unwrap();
    assert!(!vectors.is_empty());
    for vector in vectors {
        let description = text(&vector["description"]);
        assert!(
            description.starts_with("computeSummaryStats"),
            "unhandled vector: {description}"
        );
        let got = compute_summary_stats(&decode_all(&vector["inputs"]));
        let got: Value = serde_json::from_str(&to_string(&got).unwrap()).unwrap();
        let tolerance = decode(&vector["tolerance"]);
        for (key, expected) in vector["expected"].as_object().unwrap() {
            let pairs: Vec<(&Value, &Value)> = match expected.as_array() {
                Some(items) => items
                    .iter()
                    .enumerate()
                    .map(|(i, e)| (&got[key][i], e))
                    .collect(),
                None => vec![(&got[key], expected)],
            };
            for (actual, expected) in pairs {
                if expected.is_null() {
                    assert!(actual.is_null(), "{description}: {key} {actual}");
                } else {
                    assert!(
                        (decode(actual) - decode(expected)).abs() <= tolerance,
                        "{description}: {key} {actual} != {expected}"
                    );
                }
            }
        }
    }
}

#[test]
fn non_finite_statistics_survive_a_round_trip_as_nan() {
    let json = json!({"deltas": {"m": null}, "ratios": {"m": null}, "pValue": null});
    let comparison: ComparisonMetrics = from(&json);
    assert!(comparison.ratios["m"].is_nan());
    assert!(comparison.p_value.is_some_and(f64::is_nan));
    assert_eq!(comparison.effect_size, None);
    assert_eq!(
        to_string(&comparison).unwrap(),
        r#"{"deltas":{"m":null},"ratios":{"m":null},"pValue":null}"#
    );

    let empty = compute_summary_stats(&[]);
    let read: SummaryStats = serde_json::from_str(&to_string(&empty).unwrap()).unwrap();
    assert!(read.mean.is_nan() && read.std.is_none());
}
