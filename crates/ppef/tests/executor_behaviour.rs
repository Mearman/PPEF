//! Behaviour asserted by the 2.x tests beyond the recorded fixtures, and the defects fixed in the port.

mod executor_support;

use std::rc::Rc;

use executor_support::*;
use futures::executor::block_on;
use ppef::executor::checkpoint::{CheckpointData, CheckpointManager};
use ppef::executor::memory::{
    MemoryMonitor, MemoryMonitorConfig, MemoryStats, MemoryWarningLevel, emergency_threshold_mb,
};
use ppef::executor::platform::{NullLogger, Platform, SystemClock, iso_timestamp};
use ppef::executor::resources::{resource_limits, worker_count};
use ppef::executor::shard::{ShardResponse, combine_shards, shard_runs};
use ppef::executor::storage::{
    CheckpointMode, CheckpointStorage, FileStorage, NativeFileSystem, checkpoint_storage,
    find_shards, git_commit,
};
use ppef::executor::threaded::run_threaded;
use ppef::executor::{Definitions, ExecutionSummary, Executor, ExecutorConfig, ExecutorError};
use serde_json::{Value, json};

fn definitions(behaviour: Value, cases: &[&str]) -> Definitions<Value> {
    Definitions {
        suts: vec![sut("s", behaviour)],
        cases: cases.iter().map(|id| case(id)).collect(),
        metrics: Rc::new(NumericFields),
    }
}

fn run(
    config: ExecutorConfig,
    platform: Platform,
    definitions: &Definitions<Value>,
) -> ExecutionSummary {
    let executor = Executor::new(config, platform).unwrap();
    block_on(executor.execute(definitions, None, &())).unwrap()
}

#[test]
fn a_panic_is_a_failed_run() {
    let summary = run(
        ExecutorConfig::default(),
        platform(),
        &definitions(json!({"kind": "panic"}), &["a", "b"]),
    );
    assert_eq!((summary.failed_runs, summary.results.len()), (2, 2));
    assert_eq!(summary.errors[0].error, "kaboom");
}

#[test]
fn a_configured_schema_needs_a_compiler() {
    let config = ExecutorConfig {
        output_schema: Some(json!({"type": "object"})),
        ..ExecutorConfig::default()
    };
    let without = Platform {
        schemas: None,
        ..platform()
    };
    assert!(matches!(
        Executor::<Value>::new(config, without),
        Err(ExecutorError::SchemaCompilerMissing)
    ));
}

#[test]
fn memory_thresholds() {
    let monitor = MemoryMonitor::new(
        MemoryMonitorConfig::default(),
        Rc::new(FixedMemory(100.0)),
        Rc::new(SystemClock),
        Rc::new(NullLogger),
    );
    let level = |rss_mb| {
        monitor.warning_level(&MemoryStats {
            rss_mb,
            ..MemoryStats::default()
        })
    };
    assert_eq!(level(100.0), MemoryWarningLevel::Normal);
    assert_eq!(level(1024.0), MemoryWarningLevel::Warning);
    assert_eq!(level(2048.0), MemoryWarningLevel::Critical);
    assert_eq!(level(13107.0), MemoryWarningLevel::Emergency);
    assert_eq!(emergency_threshold_mb(Some(1000.0)), 800.0);
    assert_eq!(emergency_threshold_mb(Some(0.0)), 13107.0);
    assert_eq!(
        MemoryMonitor::format(&monitor.stats()),
        "RSS: 100.0MB, Heap: 0.0MB"
    );
}

#[test]
fn memory_pressure_fails_runs() {
    let at = |megabytes| Platform {
        memory: Some(Rc::new(FixedMemory(megabytes))),
        ..platform()
    };
    let emergency = run(
        ExecutorConfig::default(),
        at(20_000.0),
        &definitions(json!({}), &["a"]),
    );
    assert_eq!(
        emergency.errors[0].error,
        "Memory at emergency level before execution. Aborting."
    );

    // As in 2.x, the critical level needs an explicit threshold and fails only the run in which it is first reached.
    let unset = ExecutorConfig {
        abort_on_memory_critical: true,
        ..ExecutorConfig::default()
    };
    assert_eq!(
        run(unset.clone(), at(5000.0), &definitions(json!({}), &["a"])).failed_runs,
        0
    );
    let set = ExecutorConfig {
        memory_critical_threshold_mb: Some(2048.0),
        ..unset
    };
    let critical = run(set, at(5000.0), &definitions(json!({}), &["a", "b"]));
    assert_eq!((critical.failed_runs, critical.successful_runs), (1, 1));
    assert_eq!(
        critical.errors[0].error,
        "Memory critical threshold exceeded (5000.0MB). Aborting execution."
    );
}

#[test]
fn resources_take_a_share_of_the_machine() {
    let limits = resource_limits(0.75, 8, 16 << 30, None);
    assert_eq!(
        (
            limits.max_workers,
            limits.max_memory_mb,
            limits.max_concurrent_io
        ),
        (6, 2048, 75)
    );
    let none = resource_limits(-0.5, 8, 16 << 30, Some(40));
    assert_eq!(
        (none.max_workers, none.max_memory_mb, none.max_concurrent_io),
        (0, 0, 0)
    );
    assert_eq!(resource_limits(1.5, 8, 16 << 30, None).max_workers, 8);
    assert_eq!(
        resource_limits(0.75, 8, 16 << 30, Some(1)).max_concurrent_io,
        1
    );
    assert_eq!(worker_count(None, 6), 6);
    assert_eq!(worker_count(Some(100), 6), 6);
    assert_eq!(worker_count(Some(2), 6), 2);
    assert_eq!(worker_count(None, 0), 1);
}

#[test]
fn timestamps_are_iso_8601() {
    assert_eq!(iso_timestamp(0.0), "1970-01-01T00:00:00.000Z");
    assert_eq!(iso_timestamp(951_827_696_789.9), "2000-02-29T12:34:56.789Z");
    assert_eq!(iso_timestamp(-1.0), "1969-12-31T23:59:59.999Z");
}

fn file_manager(path: &std::path::Path, platform: &Platform) -> CheckpointManager {
    let storage = FileStorage::new(
        path.to_str().unwrap(),
        Rc::new(NativeFileSystem),
        Rc::new(SystemClock),
        Rc::new(NullLogger),
    );
    CheckpointManager::new(Rc::new(storage), platform)
}

#[test]
fn a_checkpoint_resumes_and_merges() {
    let platform = platform();
    let directory = scratch();
    let definitions = definitions(json!({"value": {"score": 1}}), &["a", "b"]);
    let executor = Executor::new(ExecutorConfig::default(), platform.clone()).unwrap();
    let planned = executor.plan(&definitions.suts, &definitions.cases);

    let manager = file_manager(&directory.join("checkpoint.json"), &platform);
    assert_eq!(manager.summary(), "No checkpoint");
    assert!(!block_on(manager.load()));
    block_on(executor.execute(&definitions, Some(&planned[..1]), &manager)).unwrap();
    assert!(
        !manager.exists(),
        "saving incrementally leaves memory as it was"
    );
    assert!(block_on(manager.load()));
    assert!(manager.is_completed(&planned[0].run_id));
    assert_eq!(manager.filter_remaining(&planned), planned[1..]);
    assert!(
        manager.is_stale(&definitions.suts, &definitions.cases, executor.config(), 2),
        "the hash is pending"
    );
    let result = manager.results()[0].clone();
    block_on(manager.save_incremental(&result)).unwrap();
    assert!(block_on(manager.load()));
    assert_eq!(manager.data().unwrap().completed_run_ids.len(), 1);

    let shard =
        file_manager(&directory.join("checkpoint-worker-00.json"), &platform).for_worker(0, 1);
    block_on(executor.execute(&definitions, Some(&planned[1..]), &shard)).unwrap();
    let shards = block_on(find_shards(&NativeFileSystem, directory.to_str().unwrap()));
    let merged = block_on(manager.merge_shards(Rc::new(NativeFileSystem), &shards)).unwrap();
    assert_eq!(merged.completed_run_ids.len(), 2);
    assert_eq!(manager.progress().completed, 2);
    manager.invalidate();
    assert!(!manager.exists());
}

fn git(directory: &std::path::Path, args: &[&str]) {
    let mut command = std::process::Command::new("git");
    command.current_dir(directory).args(args);
    for variable in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
    ] {
        command.env_remove(variable);
    }
    assert!(command.output().unwrap().status.success(), "git {args:?}");
}

#[test]
fn a_git_checkpoint_can_be_saved_repeatedly_and_listed() {
    let platform = platform();
    let repository = scratch();
    git(&repository, &["init", "-q"]);
    git(&repository, &["config", "user.name", "t"]);
    git(&repository, &["config", "user.email", "t@example.com"]);
    assert_eq!(
        checkpoint_storage(CheckpointMode::Auto, "ns", Some(&repository), &platform).kind(),
        "file"
    );
    git(
        &repository,
        &[
            "commit",
            "-q",
            "--allow-empty",
            "--no-gpg-sign",
            "-m",
            "init",
        ],
    );
    assert_eq!(
        checkpoint_storage(CheckpointMode::Auto, "ns", Some(&repository), &platform).kind(),
        "git"
    );

    let storage =
        ppef::executor::storage::GitStorage::new("ns", &repository, Rc::clone(&platform.clock));
    assert!(!block_on(storage.exists()));
    let mut data = CheckpointData::empty("then");
    block_on(storage.save(&mut data)).unwrap();
    data.total_planned = 3;
    block_on(storage.save(&mut data)).unwrap();
    assert_eq!(block_on(storage.load()).unwrap().unwrap(), data);
    let history = storage.list_history();
    assert_eq!(history, [(git_commit(&repository).unwrap(), data)]);
    block_on(storage.delete()).unwrap();
    assert!(!block_on(storage.exists()));
}

#[test]
fn a_failed_worker_fails_each_of_its_runs() {
    let definitions = definitions(json!({}), &["a", "b", "c"]);
    let executor = Executor::new(ExecutorConfig::default(), platform()).unwrap();
    let planned = executor.plan(&definitions.suts, &definitions.cases);
    let shards = shard_runs(&planned, 2);
    let done = block_on(executor.execute(&definitions, Some(&shards[0].runs), &())).unwrap();
    let responses = vec![
        done.into(),
        ShardResponse::Error {
            error: "crashed".to_owned(),
        },
    ];
    let mut summary = combine_shards(&shards, responses, 1.0);
    executor.record_failures(
        &mut summary,
        &planned,
        &definitions.suts,
        &definitions.cases,
    );
    assert_eq!(
        (
            summary.total_runs,
            summary.successful_runs,
            summary.failed_runs,
            summary.results.len()
        ),
        (3, 2, 1, 3)
    );
}

/// Worker execution in 2.x dropped the configured metrics extractor (issue 45), and with several workers ran the whole plan in each.
#[test]
fn threads_run_each_planned_run_once_with_the_configured_metrics() {
    let factory = || {
        Ok(definitions(
            json!({"value": {"score": 1}}),
            &["a", "b", "c", "d"],
        ))
    };
    let mut observed = 0;
    let summary = run_threaded(
        &ExecutorConfig::default(),
        &factory,
        &platform,
        Some(2),
        None,
        |_| {
            observed += 1;
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(
        (
            summary.total_runs,
            summary.successful_runs,
            summary.failed_runs,
            observed
        ),
        (4, 4, 0, 4)
    );
    let mut ids: Vec<&str> = summary
        .results
        .iter()
        .map(|result| result.run.run_id.as_str())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 4);
    assert!(
        summary
            .results
            .iter()
            .all(|result| result.metrics.numeric["score"] == 1.0)
    );
}

#[test]
fn the_native_environment_reports_this_process() {
    let native = Platform::native();
    assert!(native.memory.unwrap().usage().rss_bytes > 0.0);
    let runtime = native.provenance.runtime();
    assert!(
        ["platform", "arch"]
            .iter()
            .all(|key| runtime.contains_key(*key))
    );
    let limits = ppef::executor::resources::calculate_resources_sync(1.0);
    assert!(limits.max_workers > 0 && limits.max_memory_mb > 0);
}

/// One thread, a passing subject and then a failing one.
fn pass_then_fail() -> ppef::host::HostResult<Definitions<Value>> {
    Ok(Definitions {
        suts: vec![
            sut("good", json!({"value": {}})),
            sut("bad", json!({"kind": "throw", "message": "boom"})),
        ],
        cases: vec![case("a")],
        metrics: Rc::new(NumericFields),
    })
}

#[test]
fn a_stopped_thread_keeps_the_results_it_had_sent() {
    let config = ExecutorConfig {
        continue_on_error: false,
        ..ExecutorConfig::default()
    };
    let mut observed = Vec::new();
    let summary = run_threaded(
        &config,
        &pass_then_fail,
        &platform,
        Some(1),
        None,
        |result| {
            observed.push(result.run.sut.clone());
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(observed, ["good"]);
    assert_eq!(
        (
            summary.successful_runs,
            summary.failed_runs,
            summary.results.len()
        ),
        (1, 1, 2)
    );
    assert_eq!(summary.results[0].error, None);
    assert_eq!(summary.errors[0].run_id, summary.results[1].run.run_id);
}

#[test]
fn a_failing_observer_fails_its_run_and_keeps_the_summary() {
    let summary = run_threaded(
        &ExecutorConfig::default(),
        &pass_then_fail,
        &platform,
        Some(1),
        None,
        |_| Err(ppef::host::HostError("disk full".to_owned())),
    )
    .unwrap();
    assert_eq!(
        (
            summary.successful_runs,
            summary.failed_runs,
            summary.results.len()
        ),
        (0, 2, 2)
    );
    assert!(
        summary
            .errors
            .iter()
            .any(|failure| failure.error == "disk full")
    );
}

#[test]
fn the_platform_memory_limit_sets_the_emergency_threshold() {
    let limited = Platform {
        memory_limit_mb: Some(100.0),
        ..platform()
    };
    let summary = run(
        ExecutorConfig::default(),
        limited,
        &definitions(json!({}), &["a"]),
    );
    assert_eq!(
        summary.errors[0].error,
        "Memory at emergency level before execution. Aborting."
    );
}

#[test]
fn checkpoint_edge_cases() {
    let platform = platform();
    let directory = scratch();
    let definitions = definitions(json!({"value": {}}), &["a", "b", "c"]);
    let results = run(ExecutorConfig::default(), platform.clone(), &definitions).results;

    let path = directory.join("shard.json");
    let manager = file_manager(&path, &platform).for_worker(2, 4);
    manager.merge_results(&results[..2]);
    manager.merge_results(&results[..2]);
    let data = manager.data().unwrap();
    assert_eq!(
        (
            data.completed_run_ids.len(),
            data.worker_index,
            data.total_workers
        ),
        (2, Some(2), Some(4))
    );
    manager.initialize_empty(None, 3, None);
    manager.merge_results(&results[..2]);
    assert_eq!(manager.progress().percent, 67.0);

    std::fs::write(&path, "not json").unwrap();
    assert!(!block_on(manager.load()));
    block_on(manager.save_incremental(&results[0])).unwrap();
    assert!(block_on(manager.load()));
    assert_eq!(manager.data().unwrap().worker_index, Some(2));

    // A directory cannot be written as a file.
    let unwritable = file_manager(&directory, &platform);
    assert!(block_on(unwritable.save_incremental(&results[0])).is_err());
    unwritable.merge_results(&results);
    block_on(unwritable.save());
}
