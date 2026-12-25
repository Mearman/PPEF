mod executor_support;

use executor_support::*;
use ppef::executor::run_id::{
    RunIdInputs, canonicalize, generate_config_hash, generate_run_id, parse_run_id, validate_run_id,
};

#[test]
fn run_ids_match() {
    for case in recorded("run_id", "canonicalize") {
        assert_eq!(
            canonicalize(&case["args"][0]),
            case["expected"].as_str().unwrap(),
            "{}",
            case["name"]
        );
    }
    let inputs =
        |value: &serde_json::Value| serde_json::from_value::<RunIdInputs>(value.clone()).unwrap();
    for case in recorded("run_id", "generateRunId") {
        assert_eq!(
            generate_run_id(&inputs(&case["args"][0])),
            case["expected"],
            "{}",
            case["name"]
        );
    }
    for case in recorded("run_id", "generateConfigHash") {
        assert_eq!(
            generate_config_hash(&case["args"][0]),
            case["expected"],
            "{}",
            case["name"]
        );
    }
    for case in recorded("run_id", "validateRunId") {
        let run_id = case["args"][0].as_str().unwrap();
        assert_eq!(
            validate_run_id(run_id, &inputs(&case["args"][1])),
            case["expected"],
            "{}",
            case["name"]
        );
    }
    for case in recorded("run_id", "parseRunId") {
        let parsed = parse_run_id(case["args"][0].as_str().unwrap());
        assert_eq!(text(&parsed), text(&case["expected"]), "{}", case["name"]);
    }
}
