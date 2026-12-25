#![cfg(unix)]

mod executor_support;

use std::rc::Rc;

use executor_support::*;
use futures::executor::block_on;
use ppef::executor::binary::{
    BinarySut, BinarySutDefinition, CreateBinarySutOptions, IoFormat, NativeProcessRunner,
    deserialize_output, serialize_input,
};
use serde_json::{Value, json};

fn format(value: &Value) -> Option<IoFormat> {
    serde_json::from_value(value.clone()).unwrap()
}

#[test]
fn formats_match() {
    for case in recorded("binary", "serialize") {
        let args = &case["args"];
        assert_eq!(
            serialize_input(format(&args["format"]).unwrap(), &args["value"]),
            case["expected"].as_str().unwrap(),
            "{}",
            case["name"]
        );
    }
    for case in recorded("binary", "deserialize") {
        let args = &case["args"];
        match deserialize_output(format(&args["format"]), args["stdout"].as_str().unwrap()) {
            Ok(value) => assert_eq!(
                text(&value),
                text(&case["expected"]["value"]),
                "{}",
                case["name"]
            ),
            // The parsers word their errors differently.
            Err(_) => assert_eq!(case["expected"]["error"], true, "{}", case["name"]),
        }
    }
}

#[test]
fn processes_behave_as_recorded() {
    for case in recorded("binary", "run") {
        let config = serde_json::from_value(case["args"]["config"].clone()).unwrap();
        let sut = BinarySut::new("x", config, Rc::new(NativeProcessRunner));
        let outcome = match block_on(sut.invoke(&case["args"]["inputs"])) {
            Ok(value) => json!({"value": value}),
            Err(error) => json!({"error": error.0}),
        };
        assert_eq!(text(&outcome), text(&case["expected"]), "{}", case["name"]);
    }
}

#[test]
fn created_subjects_match() {
    for case in recorded("binary", "create") {
        let options: CreateBinarySutOptions =
            serde_json::from_value(case["args"]["options"].clone()).unwrap();
        let registration = serde_json::from_value(
            json!({"id": "r", "name": "r", "version": "1", "role": "primary"}),
        )
        .unwrap();
        let definition =
            BinarySutDefinition::<Value>::new(registration, options, Rc::new(NativeProcessRunner));
        let sut = definition
            .instantiate(case["args"]["config"].as_object())
            .unwrap();
        let config = sut.config();
        let found = json!({
            "id": sut.id(),
            "command": config.command,
            "timeout": config.timeout,
            "inputFormat": config.input_format,
            "successExitCode": config.success_exit_code,
        });
        assert_eq!(text(&found), text(&case["expected"]), "{}", case["name"]);
    }
}

#[test]
fn a_program_that_ignores_a_large_input_is_not_an_error() {
    let config = serde_json::from_value(json!({"command": "true"})).unwrap();
    let sut = BinarySut::new("x", config, Rc::new(NativeProcessRunner));
    assert_eq!(
        block_on(sut.invoke(&json!({"big": "x".repeat(1_000_000)}))).unwrap(),
        Value::Null
    );
}
