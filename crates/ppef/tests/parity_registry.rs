mod executor_support;

use std::rc::Rc;

use executor_support::*;
use futures::executor::block_on;
use ppef::host::{CaseDefinition, SutDefinition};
use ppef::registry::{CaseRegistry, RegistryError, SutRegistry};
use ppef::types::SutRole;
use serde_json::{Value, json};

fn failure<T>(outcome: Result<T, RegistryError>) -> Value {
    match outcome {
        Ok(_) => json!({"ok": null}),
        Err(error) => json!({"error": error.to_string()}),
    }
}

#[test]
fn sut_registry_matches() {
    for case in recorded("registry", "sutRegistry") {
        let definitions: Vec<Rc<dyn SutDefinition<Value>>> = case["args"]["suts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|registration| {
                Rc::new(FakeSut {
                    registration: serde_json::from_value(registration.clone()).unwrap(),
                    behaviour: Value::Null,
                    received: Received::default(),
                }) as Rc<dyn SutDefinition<Value>>
            })
            .collect();
        let mut registry = SutRegistry::<Value>::new();
        for definition in &definitions {
            registry.register(Rc::clone(definition)).unwrap();
        }
        let ids = |list: Vec<Rc<dyn SutDefinition<Value>>>| {
            list.iter()
                .map(|one| one.registration().id.clone())
                .collect::<Vec<_>>()
        };
        let found = json!({
            "duplicate": failure(registry.register(Rc::clone(&definitions[0])).map(drop)),
            "missing": failure(registry.get_or_throw("zz")),
            "createMissing": failure(registry.create("zz", None)),
            "list": registry.list(),
            "primary": ids(registry.get_by_role(SutRole::Primary)),
            "baseline": ids(registry.get_by_role(SutRole::Baseline)),
            "y": ids(registry.get_by_tag("y")),
            "none": ids(registry.get_by_tag("none")),
            "size": registry.len(),
            "has": [registry.has("p"), registry.has("zz")],
        });
        assert_eq!(text(&found), text(&case["expected"]));
        registry.clear();
        assert!(registry.is_empty());
    }
}

#[test]
fn case_registry_matches() {
    for case in recorded("registry", "caseRegistry") {
        let definitions: Vec<Rc<dyn CaseDefinition<Value>>> = case["args"]["cases"]
            .as_array()
            .unwrap()
            .iter()
            .map(|one| {
                Rc::new(FakeCase {
                    case: serde_json::from_value(one.clone()).unwrap(),
                    resource: one["caseId"].clone(),
                    inputs: json!({"id": one["caseId"]}),
                    load_delay: None,
                    load_error: None,
                }) as Rc<dyn CaseDefinition<Value>>
            })
            .collect();
        let mut registry = CaseRegistry::<Value>::new();
        registry.register_all(definitions.iter().cloned()).unwrap();
        let ids = |list: Vec<Rc<dyn CaseDefinition<Value>>>| {
            list.iter()
                .map(|one| one.case().case_id.clone())
                .collect::<Vec<_>>()
        };
        let found = json!({
            "duplicate": failure(registry.register(Rc::clone(&definitions[0])).map(drop)),
            "missing": failure(registry.get_or_throw("zz")),
            "missingInputs": failure(registry.get_inputs("zz")),
            "inputs": registry.get_inputs("2").unwrap(),
            "input": block_on(registry.get_input("2")).unwrap(),
            "list": registry.list(),
            "a": ids(registry.get_by_class("a")),
            "t": ids(registry.get_by_tag("t")),
            "classes": registry.list_classes(),
            "size": registry.len(),
            "has": [registry.has("1"), registry.has("zz")],
        });
        assert_eq!(text(&found), text(&case["expected"]));
    }
}
