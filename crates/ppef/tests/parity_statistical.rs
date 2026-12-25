mod parity_support;

use parity_support::{Case, decode, decode_all, document, error, from, num, nums, replay, text};
use ppef::statistical::*;
use serde_json::{Value, json};

fn options(value: &Value) -> BootstrapOptions {
    let mut options = BootstrapOptions::default();
    if let Some(level) = value.get("level") {
        options.level = decode(level);
    }
    if let Some(iterations) = value.get("iterations") {
        options.iterations = from(iterations);
    }
    if let Some(seed) = value.get("seed") {
        options.seed = decode(seed);
    }
    options
}

fn interval(result: Result<ConfidenceInterval, StatisticalError>) -> Value {
    match result {
        Ok(i) => json!({"lower": num(i.lower), "upper": num(i.upper), "level": num(i.level)}),
        Err(e) => error(e),
    }
}

fn run(case: &Case) -> Value {
    let args = &case.args;
    let values = || decode_all(&args["values"]);
    match case.function.as_str() {
        "compensatedSum" => num(compensated_sum(values())),
        "mean" => num(mean(&values())),
        "sampleStd" => num(sample_std(&values())),
        "cohensDz" => cohens_dz(&values()).map_or(Value::Null, num),
        "sortedQuantile" => num(sorted_quantile(
            &decode_all(&args["sorted"]),
            decode(&args["p"]),
        )),
        "wilcoxonSignedRank" => {
            let r = wilcoxon_signed_rank(&values());
            json!({"statistic": num(r.statistic), "pValue": num(r.p_value), "n": r.n, "method": r.method})
        }
        "confidenceInterval" => match confidence_interval(&values()) {
            Ok(b) => json!({"lower": num(b.lower), "upper": num(b.upper)}),
            Err(e) => error(e),
        },
        "bootstrapMeanInterval" => interval(bootstrap_mean_interval(
            &values(),
            options(&args["options"]),
        )),
        "bootstrapIndependentDifferenceInterval" => {
            interval(bootstrap_independent_difference_interval(
                &decode_all(&args["first"]),
                &decode_all(&args["second"]),
                options(&args["options"]),
            ))
        }
        "mannWhitneyUTest" => {
            let r = mann_whitney_u_test(&decode_all(&args["a"]), &decode_all(&args["b"]));
            json!({"u": num(r.u), "pValue": num(r.p_value), "significant": r.significant})
        }
        "cohensD" => num(cohens_d(&decode_all(&args["a"]), &decode_all(&args["b"]))),
        "standardNormalCDF" => num(standard_normal_cdf(decode(&args["z"]))),
        "normalCDF" => num(normal_cdf(decode(&args["z"]))),
        "standardNormalQuantile" => {
            standard_normal_quantile(decode(&args["p"])).map_or_else(error, num)
        }
        "createRandom" => create_random(decode(&args["seed"]))
            .take(from(&args["count"]))
            .collect::<Vec<u32>>()
            .into(),
        "benjaminiHochberg" => {
            let alpha = if args["alpha"].is_null() {
                0.05
            } else {
                decode(&args["alpha"])
            };
            let r = benjamini_hochberg(&decode_all(&args["pValues"]), alpha);
            json!({"adjusted": nums(&r.adjusted), "rejected": r.rejected})
        }
        "constants" => json!({
            "iterations": DEFAULT_BOOTSTRAP_ITERATIONS,
            "seed": num(DEFAULT_BOOTSTRAP_SEED),
            "level": DEFAULT_CONFIDENCE_LEVEL,
            "wilcoxonExactLimit": WILCOXON_EXACT_LIMIT,
        }),
        other => panic!("unknown function {other} in {}", text(&json!(case.name))),
    }
}

#[test]
fn recorded_statistical_cases() {
    replay("statistical", run);
}

#[test]
fn inference_conformance_vectors() {
    let vectors = document("spec/conformance/inference-vectors.json");
    let tolerance = decode(&vectors["tolerance"]);
    let close = |actual: f64, expected: f64, what: &str| {
        let scale = expected.abs().max(1e-300);
        assert!(
            (actual - expected).abs() <= tolerance * scale.min(1.0),
            "{what}: {actual} != {expected}"
        );
    };
    let stream: Vec<u32> = from(&vectors["rng42"]);
    assert_eq!(
        create_random(42.0).take(stream.len()).collect::<Vec<_>>(),
        stream
    );

    for (name, vector) in vectors["ci"].as_object().unwrap() {
        for (level, key) in [(0.95, "95"), (0.99, "99")] {
            let options = BootstrapOptions {
                level,
                ..Default::default()
            };
            let got = bootstrap_mean_interval(&decode_all(&vector["values"]), options).unwrap();
            close(got.lower, decode(&vector[key][0]), name);
            close(got.upper, decode(&vector[key][1]), name);
        }
    }
    let independent = &vectors["independent"];
    let got = bootstrap_independent_difference_interval(
        &decode_all(&independent["first"]),
        &decode_all(&independent["second"]),
        BootstrapOptions::default(),
    )
    .unwrap();
    close(got.lower, decode(&independent["95"][0]), "independent");
    close(got.upper, decode(&independent["95"][1]), "independent");

    for (name, vector) in vectors["wilcoxon"].as_object().unwrap() {
        let got = wilcoxon_signed_rank(&decode_all(&vector["differences"]));
        assert_eq!(got.statistic, decode(&vector["statistic"]), "{name}");
        close(got.p_value, decode(&vector["pValue"]), name);
    }
    let adjusted = benjamini_hochberg(&decode_all(&vectors["bh"]["pValues"]), 0.05).adjusted;
    for (got, expected) in adjusted.iter().zip(decode_all(&vectors["bh"]["adjusted"])) {
        close(*got, expected, "bh");
    }
    for (z, expected) in vectors["normal"].as_object().unwrap() {
        let z: f64 = z.parse().unwrap();
        close(standard_normal_cdf(z), decode(expected), "cdf");
        if z.abs() < 5.0 {
            assert!((standard_normal_quantile(decode(expected)).unwrap() - z).abs() < 1e-8);
        }
    }
}

#[test]
fn statistical_conformance_vectors() {
    let document = document("spec/conformance/statistical-vectors.json");
    let vectors = document["vectors"].as_array().unwrap();
    assert!(!vectors.is_empty());
    for vector in vectors {
        let inputs = &vector["inputs"];
        let tolerance = decode(&vector["tolerance"]);
        let close = |actual: f64, key: &str| {
            let expected = decode(&vector["expected"][key]);
            assert!(
                (actual - expected).abs() <= tolerance,
                "{}: {key} {actual} != {expected}",
                vector["description"]
            );
        };
        match text(&vector["function"]) {
            "normalCDF" => close(normal_cdf(decode(&inputs["z"])), "result"),
            "mannWhitneyUTest" => {
                let got = mann_whitney_u_test(
                    &decode_all(&inputs["sampleA"]),
                    &decode_all(&inputs["sampleB"]),
                );
                close(got.u, "u");
                close(got.p_value, "pValue");
                assert_eq!(json!(got.significant), vector["expected"]["significant"]);
            }
            "cohensD" => close(
                cohens_d(
                    &decode_all(&inputs["sampleA"]),
                    &decode_all(&inputs["sampleB"]),
                ),
                "result",
            ),
            "confidenceInterval" => {
                let got = confidence_interval(&decode_all(&inputs["values"])).unwrap();
                close(got.lower, "lower");
                close(got.upper, "upper");
            }
            other => panic!("unknown conformance function {other}"),
        }
    }
}

#[test]
fn a_nan_difference_terminates_with_nan() {
    let result = wilcoxon_signed_rank(&[1.0, f64::NAN, -2.0]);
    assert!(result.statistic.is_nan() && result.p_value.is_nan());
    assert_eq!(result.n, 3);
}

#[test]
fn large_inputs_with_nan_do_not_panic() {
    let values: Vec<f64> = (0..500)
        .map(|i| {
            if i % 7 == 0 {
                f64::NAN
            } else {
                f64::from(i * 31 % 101)
            }
        })
        .collect();
    let _ = mann_whitney_u_test(&values, &values);
    let _ = benjamini_hochberg(&values, 0.05);
}
