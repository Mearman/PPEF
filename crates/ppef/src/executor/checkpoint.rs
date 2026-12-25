//! Resumable execution: the checkpoint file format, staleness, incremental saving and shard merging.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use futures::future::LocalBoxFuture;
use futures::lock::Mutex;
use indexmap::{IndexMap, IndexSet};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::platform::{Clock, Logger, Platform};
use super::run_id::sha256_hex_prefix;
use super::runner::{ExecutorConfig, PlannedRun, RunObserver};
use super::storage::{CheckpointStorage, FileStorage, FileSystem};
use crate::host::{CaseDefinition, HostResult, HostValue, SutDefinition};
use crate::types::EvaluationResult;

/// The configuration hash of a checkpoint whose configuration is not yet known.
const PENDING: &str = "pending";

/// The content of a checkpoint file, as 2.x wrote it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct CheckpointData {
    /// See [`config_hash`].
    pub config_hash: String,
    pub created_at: String,
    pub updated_at: String,
    pub completed_run_ids: Vec<String>,
    /// Results by run identifier.
    pub results: crate::json::Table<EvaluationResult>,
    pub total_planned: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub git_commit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worker_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_workers: Option<usize>,
}

impl CheckpointData {
    /// An empty checkpoint created at `now`.
    pub fn empty(now: &str) -> Self {
        Self {
            config_hash: PENDING.to_owned(),
            created_at: now.to_owned(),
            updated_at: now.to_owned(),
            completed_run_ids: Vec::new(),
            results: IndexMap::new(),
            total_planned: 0,
            git_commit: None,
            worker_index: None,
            total_workers: None,
        }
    }

    /// The text of the file, two space indented.
    pub fn to_file_text(&self) -> String {
        crate::json::to_string_pretty(self, "  ").expect("checkpoint data always serialises")
    }
}

/// The hash that tells whether a checkpoint belongs to these subjects, cases, settings and run count.
pub fn config_hash<V: HostValue>(
    suts: &[Rc<dyn SutDefinition<V>>],
    cases: &[Rc<dyn CaseDefinition<V>>],
    config: &ExecutorConfig,
    total_runs: usize,
) -> String {
    let suts: Vec<Value> = suts
        .iter()
        .map(|sut| json!({"id": sut.registration().id, "version": sut.registration().version}))
        .collect();
    let cases: Vec<Value> = cases
        .iter()
        .map(|case| json!({"id": case.case().case_id, "version": case.case().version.as_deref().unwrap_or("1.0.0")}))
        .collect();
    let signature = json!({
        "suts": suts,
        "cases": cases,
        "executorConfig": {"repetitions": config.repetitions, "seedBase": config.seed_base, "timeoutMs": config.timeout_ms},
        "totalRuns": total_runs,
    });
    // Key order is part of the signature, so this is not the canonical form.
    sha256_hex_prefix(
        &crate::json::to_string(&signature).expect("a JSON value always serialises"),
        16,
    )
}

/// Combine a main checkpoint with worker shards: run identifiers are united and later results win.
pub fn merge_checkpoints(
    main: Option<&CheckpointData>,
    shards: Vec<CheckpointData>,
    now: &str,
) -> CheckpointData {
    let mut merged = match main {
        Some(main) => CheckpointData {
            updated_at: now.to_owned(),
            worker_index: None,
            total_workers: None,
            ..main.clone()
        },
        None => CheckpointData {
            config_hash: String::new(),
            ..CheckpointData::empty(now)
        },
    };
    for shard in shards {
        merged.completed_run_ids.extend(shard.completed_run_ids);
        merged.results.extend(shard.results);
        merged.total_planned = merged.total_planned.max(shard.total_planned);
        if shard.created_at < merged.created_at {
            merged.created_at = shard.created_at;
        }
        if merged.config_hash.is_empty() && shard.config_hash != PENDING {
            merged.config_hash = shard.config_hash;
        }
        if merged.git_commit.as_ref().is_none_or(String::is_empty)
            && let Some(commit) = shard.git_commit.filter(|commit| !commit.is_empty())
        {
            merged.git_commit = Some(commit);
        }
    }
    let unique: IndexSet<String> = merged.completed_run_ids.into_iter().collect();
    merged.completed_run_ids = unique.into_iter().collect();
    merged
}

/// Progress through a checkpoint.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct CheckpointProgress {
    pub completed: usize,
    pub total: usize,
    pub percent: f64,
}

#[derive(Default)]
struct State {
    data: Option<CheckpointData>,
    dirty: bool,
}

/// Keeps a checkpoint in a store. As an observer of an execution it saves each result as it arrives.
pub struct CheckpointManager {
    storage: Rc<dyn CheckpointStorage>,
    worker_index: Option<usize>,
    total_workers: Option<usize>,
    clock: Rc<dyn Clock>,
    logger: Rc<dyn Logger>,
    state: RefCell<State>,
    saving: Mutex<()>,
}

impl CheckpointManager {
    /// A manager with nothing loaded.
    pub fn new(storage: Rc<dyn CheckpointStorage>, platform: &Platform) -> Self {
        Self {
            storage,
            worker_index: None,
            total_workers: None,
            clock: Rc::clone(&platform.clock),
            logger: Rc::clone(&platform.logger),
            state: RefCell::default(),
            saving: Mutex::new(()),
        }
    }

    /// Mark checkpoints this manager creates as the shard of one worker.
    #[must_use]
    pub fn for_worker(mut self, index: usize, total: usize) -> Self {
        self.worker_index = Some(index);
        self.total_workers = Some(total);
        self
    }

    /// The kind of the store.
    pub fn storage_kind(&self) -> &'static str {
        self.storage.kind()
    }

    /// The checkpoint held in memory.
    pub fn data(&self) -> Option<CheckpointData> {
        self.state.borrow().data.clone()
    }

    /// Read the store; `false` when it holds nothing readable.
    pub async fn load(&self) -> bool {
        let data = self.storage.load().await.ok().flatten();
        let found = data.is_some();
        *self.state.borrow_mut() = State { data, dirty: false };
        found
    }

    /// Store the checkpoint if it changed since it was loaded or saved. A failure is logged, not returned.
    pub async fn save(&self) {
        let pending = {
            let state = self.state.borrow();
            state.data.clone().filter(|_| state.dirty)
        };
        let Some(mut data) = pending else { return };
        match self.storage.save(&mut data).await {
            Ok(()) => {
                *self.state.borrow_mut() = State {
                    data: Some(data),
                    dirty: false,
                }
            }
            Err(error) => self
                .logger
                .warn(&format!("Failed to save checkpoint: Error: {error}")),
        }
    }

    /// Add one result to the stored checkpoint, rereading the store first. The checkpoint in memory is not changed.
    ///
    /// # Errors
    /// Returns the store's error.
    pub async fn save_incremental(&self, result: &EvaluationResult) -> HostResult<()> {
        let _one_at_a_time = self.saving.lock().await;
        let mut data = match self.storage.load().await? {
            Some(data) => data,
            None => CheckpointData {
                worker_index: self.worker_index,
                total_workers: self.total_workers,
                ..CheckpointData::empty(&self.clock.timestamp())
            },
        };
        let run_id = &result.run.run_id;
        if !data.completed_run_ids.contains(run_id) {
            data.completed_run_ids.push(run_id.clone());
        }
        data.results.insert(run_id.clone(), result.clone());
        data.updated_at = self.clock.timestamp();
        self.storage.save(&mut data).await
    }

    /// Whether a checkpoint is held in memory.
    pub fn exists(&self) -> bool {
        self.state.borrow().data.is_some()
    }

    /// Whether the run is recorded as completed.
    pub fn is_completed(&self, run_id: &str) -> bool {
        self.state
            .borrow()
            .data
            .as_ref()
            .is_some_and(|data| data.completed_run_ids.iter().any(|id| id == run_id))
    }

    /// The completed results.
    pub fn results(&self) -> Vec<EvaluationResult> {
        self.state
            .borrow()
            .data
            .as_ref()
            .map(|data| data.results.values().cloned().collect())
            .unwrap_or_default()
    }

    /// Completed and planned runs, with the percentage rounded.
    pub fn progress(&self) -> CheckpointProgress {
        let state = self.state.borrow();
        let Some(data) = &state.data else {
            return CheckpointProgress::default();
        };
        let (completed, total) = (data.completed_run_ids.len(), data.total_planned);
        let percent = if total > 0 {
            completed as f64 / total as f64 * 100.0
        } else {
            0.0
        };
        CheckpointProgress {
            completed,
            total,
            // `Math.round` rounds halves up.
            percent: (percent + 0.5).floor(),
        }
    }

    /// Whether a checkpoint is held whose configuration hash differs from that of these arguments.
    pub fn is_stale<V: HostValue>(
        &self,
        suts: &[Rc<dyn SutDefinition<V>>],
        cases: &[Rc<dyn CaseDefinition<V>>],
        config: &ExecutorConfig,
        total_runs: usize,
    ) -> bool {
        self.state
            .borrow()
            .data
            .as_ref()
            .is_some_and(|data| data.config_hash != config_hash(suts, cases, config, total_runs))
    }

    /// Forget the checkpoint held in memory.
    pub fn invalidate(&self) {
        *self.state.borrow_mut() = State {
            data: None,
            dirty: true,
        };
    }

    /// Start a new checkpoint in memory. `hash` is that of [`config_hash`], or `None` while it is unknown; with no runs it stays unknown.
    pub fn initialize_empty(
        &self,
        hash: Option<String>,
        total_runs: usize,
        git_commit: Option<String>,
    ) {
        let empty = CheckpointData::empty(&self.clock.timestamp());
        let data = CheckpointData {
            config_hash: hash.filter(|_| total_runs > 0).unwrap_or(empty.config_hash),
            total_planned: total_runs,
            git_commit,
            worker_index: self.worker_index,
            total_workers: self.total_workers,
            ..empty
        };
        *self.state.borrow_mut() = State {
            data: Some(data),
            dirty: true,
        };
    }

    /// The runs not yet completed.
    pub fn filter_remaining(&self, planned: &[PlannedRun]) -> Vec<PlannedRun> {
        let state = self.state.borrow();
        let completed: HashSet<&str> = state
            .data
            .iter()
            .flat_map(|data| data.completed_run_ids.iter().map(String::as_str))
            .collect();
        planned
            .iter()
            .filter(|run| !completed.contains(run.run_id.as_str()))
            .cloned()
            .collect()
    }

    /// Add results whose runs are not yet recorded.
    pub fn merge_results(&self, results: &[EvaluationResult]) {
        if !self.exists() {
            self.initialize_empty(None, 0, None);
        }
        let mut state = self.state.borrow_mut();
        if let Some(data) = &mut state.data {
            for result in results {
                let run_id = &result.run.run_id;
                if !data.completed_run_ids.contains(run_id) {
                    data.completed_run_ids.push(run_id.clone());
                    data.results.insert(run_id.clone(), result.clone());
                }
            }
        }
        state.dirty = true;
    }

    /// Merge the shard files at `shard_paths` into the checkpoint held in memory, store the outcome and keep it. Unreadable shards are skipped.
    ///
    /// # Errors
    /// Returns the store's error when saving.
    pub async fn merge_shards(
        &self,
        fs: Rc<dyn FileSystem>,
        shard_paths: &[String],
    ) -> HostResult<CheckpointData> {
        let mut shards = Vec::new();
        for path in shard_paths {
            let storage = FileStorage::new(
                path.clone(),
                Rc::clone(&fs),
                Rc::clone(&self.clock),
                Rc::clone(&self.logger),
            );
            shards.extend(storage.load().await?);
        }
        let main = self.data();
        let mut merged = merge_checkpoints(main.as_ref(), shards, &self.clock.timestamp());
        self.storage.save(&mut merged).await?;
        *self.state.borrow_mut() = State {
            data: Some(merged.clone()),
            dirty: false,
        };
        Ok(merged)
    }

    /// One line describing progress.
    pub fn summary(&self) -> String {
        if !self.exists() {
            return "No checkpoint".to_owned();
        }
        let progress = self.progress();
        format!(
            "Checkpoint: {}/{} runs ({}%)",
            progress.completed, progress.total, progress.percent
        )
    }
}

impl RunObserver for CheckpointManager {
    fn on_result<'a>(&'a self, result: &'a EvaluationResult) -> LocalBoxFuture<'a, HostResult<()>> {
        Box::pin(self.save_incremental(result))
    }
}
