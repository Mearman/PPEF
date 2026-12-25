mod executor_support;

use std::rc::Rc;

use executor_support::*;
use futures::executor::block_on;
use futures::future::LocalBoxFuture;
use ppef::executor::ExecutorConfig;
use ppef::executor::checkpoint::{
    CheckpointData, CheckpointManager, config_hash, merge_checkpoints,
};
use ppef::executor::platform::{NullLogger, SystemClock};
use ppef::executor::shard::shard_path;
use ppef::executor::storage::{
    CheckpointStorage, FileStorage, FileSystem, NativeFileSystem, find_shards, git_namespace,
};
use ppef::host::{HostError, HostResult};
use serde_json::Value;

#[test]
fn configuration_hashes_match() {
    for case in recorded("checkpoint", "configHash") {
        let args = &case["args"];
        let suts: Vec<_> = args["suts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|one| {
                let registration = serde_json::from_value(
                    serde_json::json!({"id": one["id"], "name": "n", "version": one["version"], "role": "primary"}),
                )
                .unwrap();
                Rc::new(FakeSut {
                    registration,
                    behaviour: Value::Null,
                    received: Received::default(),
                }) as Rc<dyn ppef::host::SutDefinition<Value>>
            })
            .collect();
        let cases: Vec<_> = args["cases"]
            .as_array()
            .unwrap()
            .iter()
            .map(|one| {
                Rc::new(FakeCase {
                    case: ppef::types::EvaluationCase {
                        case_id: one["id"].as_str().unwrap().to_owned(),
                        version: one["version"].as_str().map(str::to_owned),
                        ..Default::default()
                    },
                    resource: Value::Null,
                    inputs: Value::Null,
                    load_delay: None,
                    load_error: None,
                }) as Rc<dyn ppef::host::CaseDefinition<Value>>
            })
            .collect();
        let config: ExecutorConfig = serde_json::from_value(args["config"].clone()).unwrap();
        let total = usize::try_from(args["totalRuns"].as_u64().unwrap()).unwrap();
        let hash = config_hash(&suts, &cases, &config, total);
        assert_eq!(hash, case["expected"]["hash"], "{}", case["name"]);
        let platform = platform();
        let storage = FileStorage::new(
            "unused",
            Rc::new(NativeFileSystem),
            Rc::new(SystemClock),
            Rc::new(NullLogger),
        );
        let manager = CheckpointManager::new(Rc::new(storage), &platform);
        manager.initialize_empty(Some(hash), total, None);
        assert_eq!(
            manager.data().unwrap().config_hash,
            case["expected"]["initialized"],
            "{}",
            case["name"]
        );
    }
}

#[test]
fn files_written_by_2x_load_and_are_written_back_byte_for_byte() {
    for case in recorded("checkpoint", "file") {
        let original = case["args"]["text"].as_str().unwrap();
        let path = scratch().join("checkpoint.json");
        std::fs::write(&path, original).unwrap();
        let storage = FileStorage::new(
            path.to_str().unwrap(),
            Rc::new(NativeFileSystem),
            Rc::new(SystemClock),
            Rc::new(NullLogger),
        );
        let data = block_on(storage.load())
            .unwrap()
            .expect("a 2.x checkpoint loads");
        assert_eq!(
            data.completed_run_ids.len(),
            case["expected"]["completed"],
            "{}",
            case["name"]
        );
        assert_eq!(data.to_file_text(), original, "{}", case["name"]);
    }
}

#[test]
fn merging_matches() {
    for case in recorded("checkpoint", "merge") {
        let name = case["name"].as_str().unwrap();
        let main: Option<CheckpointData> =
            serde_json::from_value(case["args"]["main"].clone()).unwrap();
        let shards: Vec<CheckpointData> =
            serde_json::from_value(case["args"]["shards"].clone()).unwrap();
        let merged = merge_checkpoints(main.as_ref(), shards, "now");
        let mut value = serde_json::to_value(&merged).unwrap();
        let object = value.as_object_mut().unwrap();
        object.shift_remove("updatedAt");
        if case["expected"].get("createdAt").is_none() {
            object.shift_remove("createdAt");
        }
        assert_eq!(text(&value), text(&case["expected"]), "{name}");
    }
}

struct Listing(Vec<String>);

impl FileSystem for Listing {
    fn read_file<'a>(&'a self, _: &'a str) -> LocalBoxFuture<'a, HostResult<String>> {
        Box::pin(async { Err(HostError("unused".to_owned())) })
    }
    fn write_file<'a>(&'a self, _: &'a str, _: &'a str) -> LocalBoxFuture<'a, HostResult<()>> {
        Box::pin(async { Ok(()) })
    }
    fn create_dir_all<'a>(&'a self, _: &'a str) -> LocalBoxFuture<'a, HostResult<()>> {
        Box::pin(async { Ok(()) })
    }
    fn remove_file<'a>(&'a self, _: &'a str) -> LocalBoxFuture<'a, HostResult<()>> {
        Box::pin(async { Ok(()) })
    }
    fn read_dir<'a>(&'a self, _: &'a str) -> LocalBoxFuture<'a, HostResult<Vec<String>>> {
        Box::pin(async { Ok(self.0.clone()) })
    }
}

#[test]
fn namespaces_and_shard_files_match() {
    for case in recorded("checkpoint", "getGitNamespace") {
        assert_eq!(
            git_namespace(case["args"][0].as_str().unwrap()),
            case["expected"],
            "{}",
            case["name"]
        );
    }
    for case in recorded("checkpoint", "findShards") {
        let names = serde_json::from_value(case["args"]["names"].clone()).unwrap();
        let found = block_on(find_shards(
            &Listing(names),
            case["args"]["directory"].as_str().unwrap(),
        ));
        assert_eq!(text(&found), text(&case["expected"]));
    }
    for case in recorded("checkpoint", "shardPath") {
        let paths: Vec<String> = case["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|pair| {
                shard_path(
                    pair[0].as_str().unwrap(),
                    usize::try_from(pair[1].as_u64().unwrap()).unwrap(),
                )
            })
            .collect();
        assert_eq!(text(&paths), text(&case["expected"]));
    }
}
