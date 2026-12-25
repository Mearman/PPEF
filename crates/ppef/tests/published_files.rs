//! Files of the repository that are generated from, or pin, the behaviour of the crate.

mod parity_support;

use parity_support::document;
use ppef::executor::run_id::{RunIdInputs, generate_config_hash, generate_run_id};
use ppef::schemas::ppef_schema_text;
use serde_json::Value;

#[test]
fn the_committed_schema_is_the_generated_one() {
    let committed = include_str!("../../../ppef.schema.json");
    assert_eq!(
        committed.trim_end(),
        ppef_schema_text().trim_end(),
        "run `ppef schema -o ppef.schema.json`"
    );
}

#[test]
fn run_id_conformance_vectors() {
    let vectors = document("spec/conformance/run-id-vectors.json");
    let text = |value: &Value| value.as_str().map(str::to_owned);
    let ids = vectors["runIdVectors"].as_array().unwrap();
    assert!(!ids.is_empty());
    for vector in ids {
        let inputs = &vector["inputs"];
        let inputs = RunIdInputs {
            sut_id: text(&inputs["sutId"]).unwrap(),
            case_id: text(&inputs["caseId"]).unwrap(),
            seed: inputs["seed"].as_f64(),
            config_hash: text(&inputs["configHash"]),
            repetition: inputs["repetition"].as_f64(),
        };
        assert_eq!(
            generate_run_id(&inputs),
            text(&vector["runId"]).unwrap(),
            "{vector}"
        );
    }
    let hashes = vectors["configHashVectors"].as_array().unwrap();
    assert!(!hashes.is_empty());
    for vector in hashes {
        assert_eq!(
            generate_config_hash(&vector["config"]),
            text(&vector["configHash"]).unwrap(),
            "{vector}"
        );
    }
}
