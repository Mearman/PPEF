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

#[test]
fn the_parity_list_names_every_export_of_2_0_3() {
    let list = include_str!("../../../docs/parity.md");
    let recorded = document("fixtures/recorded/exports.json");
    let exports = recorded["exports"].as_array().unwrap();
    assert!(!exports.is_empty());
    let missing: Vec<&str> = exports
        .iter()
        .map(|name| name.as_str().unwrap())
        .filter(|name| {
            !list.split('`').skip(1).step_by(2).any(|code| {
                code.split(|c: char| !c.is_alphanumeric() && c != '_')
                    .any(|word| word == *name)
            })
        })
        .collect();
    assert!(
        missing.is_empty(),
        "docs/parity.md does not name {missing:?}"
    );
}
