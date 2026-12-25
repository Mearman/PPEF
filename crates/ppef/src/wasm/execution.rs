//! Registries, the executor, checkpoints, binary subjects and the evaluators.

use std::cell::RefCell;
use std::rc::Rc;

use crate::evaluators::{self, Evaluator};
use crate::executor::binary::{BinarySut as CoreBinarySut, BinarySutConfig};
use crate::executor::checkpoint::{CheckpointData, CheckpointManager as CoreCheckpoints};
use crate::executor::storage::{CheckpointMode, CheckpointStorage, FileStorage, git_namespace};
use crate::executor::{self, Definitions, ExecutorConfig, PlannedRun, resources};
use crate::host::{HostValue, Sut};
use crate::types::{EvaluationCase, EvaluationResult, SutRegistration, SutRole};
use indexmap::IndexMap;
use serde_json::{Map, Value};
use tsify::Tsify;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::future_to_promise;

use crate::wasm::host::{self, JsCaseDefinition, JsHost, JsMetrics, JsObserver, JsSutDefinition};
use crate::wasm::js::{self, from_js, list, optional, to_js, typed, typed_list};
use crate::wasm::platform::{self, GitStorage, NodeFileSystem, NodeProcessRunner};
use crate::wasm::shapes;

type Js<T> = Result<T, JsValue>;
type TsOf<T> = <T as Tsify>::JsType;
type SutDefinitionJs = TsOf<shapes::SutDefinition>;
type CaseDefinitionJs = TsOf<shapes::CaseDefinition>;

/// Items by identifier, in registration order.
struct Named<T>(RefCell<IndexMap<String, (T, JsValue)>>);

impl<T> Default for Named<T> {
    fn default() -> Self {
        Self(RefCell::new(IndexMap::new()))
    }
}

impl<T> Named<T> {
    fn add(&self, kind: &str, id: String, item: T, value: JsValue) -> Js<()> {
        let mut items = self.0.borrow_mut();
        if items.contains_key(&id) {
            return Err(js::error(format!("{kind} already registered: {id}")));
        }
        items.insert(id, (item, value));
        Ok(())
    }

    fn value(&self, id: &str) -> Option<JsValue> {
        self.0.borrow().get(id).map(|(_, value)| value.clone())
    }

    fn require(&self, kind: &str, id: &str) -> Js<JsValue> {
        self.value(id)
            .ok_or_else(|| js::error(format!("{kind} not found: {id}")))
    }

    fn filtered<J: JsCast>(&self, keep: impl Fn(&T) -> bool) -> Vec<J> {
        self.0
            .borrow()
            .values()
            .filter(|(item, _)| keep(item))
            .map(|(_, value)| value.clone().unchecked_into())
            .collect()
    }

    fn list(&self) -> Vec<String> {
        self.0.borrow().keys().cloned().collect()
    }
}

/// Subject definitions by identifier.
#[wasm_bindgen]
#[derive(Default)]
pub struct SUTRegistry(Named<SutRegistration>);

#[wasm_bindgen]
impl SUTRegistry {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a subject; throws when its identifier is taken.
    pub fn register(
        &self,
        registration: TsOf<SutRegistration>,
        factory: TsOf<shapes::SutFactory>,
    ) -> Js<()> {
        let registration: SutRegistration = from_js(&registration.into())?;
        let factory: JsValue = factory.into();
        if !factory.is_function() {
            return Err(js::error("factory is not a function"));
        }
        let definition = js::object(&[
            ("registration", to_js(&registration)?),
            ("factory", factory),
        ]);
        self.0
            .add("SUT", registration.id.clone(), registration, definition)
    }

    pub fn get(&self, id: &str) -> Option<SutDefinitionJs> {
        self.0.value(id).map(JsCast::unchecked_into)
    }

    #[wasm_bindgen(js_name = getOrThrow)]
    pub fn get_or_throw(&self, id: &str) -> Js<SutDefinitionJs> {
        Ok(self.0.require("SUT", id)?.unchecked_into())
    }

    #[wasm_bindgen(js_name = getByRole)]
    pub fn get_by_role(&self, role: TsOf<SutRole>) -> Js<Vec<SutDefinitionJs>> {
        let role: SutRole = from_js(&role.into())?;
        Ok(self.0.filtered(|registration| registration.role == role))
    }

    #[wasm_bindgen(js_name = getByTag)]
    pub fn get_by_tag(&self, tag: &str) -> Vec<SutDefinitionJs> {
        self.0
            .filtered(|registration| registration.tags.iter().any(|own| own == tag))
    }

    pub fn list(&self) -> Vec<String> {
        self.0.list()
    }

    #[wasm_bindgen(js_name = listRegistrations)]
    pub fn list_registrations(&self) -> Js<Vec<TsOf<SutRegistration>>> {
        typed_list(
            self.0
                .0
                .borrow()
                .values()
                .map(|(registration, _)| registration),
        )
    }

    pub fn has(&self, id: &str) -> bool {
        self.0.value(id).is_some()
    }

    #[wasm_bindgen(getter)]
    pub fn size(&self) -> usize {
        self.0.0.borrow().len()
    }

    pub fn clear(&self) {
        self.0.0.borrow_mut().clear();
    }

    /// The instance the factory of `id` makes, with `config` overlaid on the registered configuration.
    pub fn create(
        &self,
        id: &str,
        config: Option<TsOf<shapes::JsonObject>>,
    ) -> Js<TsOf<shapes::Sut>> {
        let definition = JsSutDefinition::read(&self.0.require("SUT", id)?)?;
        let config: Map<String, Value> = optional(config)?;
        let instance = definition.instance(Some(&config)).map_err(js::error)?;
        Ok(instance.unchecked_into())
    }
}

/// Case definitions by identifier.
#[wasm_bindgen]
#[derive(Default)]
pub struct CaseRegistry(Named<EvaluationCase>);

#[wasm_bindgen]
impl CaseRegistry {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a case; throws when its identifier is taken.
    pub fn register(&self, definition: CaseDefinitionJs) -> Js<()> {
        let value: JsValue = definition.into();
        let case: EvaluationCase = from_js(&js::get(&value, "case"))?;
        JsCaseDefinition::read(&value)?;
        self.0.add("Case", case.case_id.clone(), case, value)
    }

    #[wasm_bindgen(js_name = registerAll)]
    pub fn register_all(&self, definitions: Vec<CaseDefinitionJs>) -> Js<()> {
        definitions
            .into_iter()
            .try_for_each(|definition| self.register(definition))
    }

    pub fn get(&self, case_id: &str) -> Option<CaseDefinitionJs> {
        self.0.value(case_id).map(JsCast::unchecked_into)
    }

    #[wasm_bindgen(js_name = getOrThrow)]
    pub fn get_or_throw(&self, case_id: &str) -> Js<CaseDefinitionJs> {
        Ok(self.0.require("Case", case_id)?.unchecked_into())
    }

    #[wasm_bindgen(js_name = getByClass)]
    pub fn get_by_class(&self, case_class: &str) -> Vec<CaseDefinitionJs> {
        self.0
            .filtered(|case| case.case_class.as_deref() == Some(case_class))
    }

    #[wasm_bindgen(js_name = getByTag)]
    pub fn get_by_tag(&self, tag: &str) -> Vec<CaseDefinitionJs> {
        self.0.filtered(|case| {
            case.tags
                .as_ref()
                .is_some_and(|tags| tags.iter().any(|own| own == tag))
        })
    }

    pub fn list(&self) -> Vec<String> {
        self.0.list()
    }

    #[wasm_bindgen(js_name = listCases)]
    pub fn list_cases(&self) -> Js<Vec<TsOf<EvaluationCase>>> {
        typed_list(self.0.0.borrow().values().map(|(case, _)| case))
    }

    #[wasm_bindgen(js_name = listClasses)]
    pub fn list_classes(&self) -> Vec<String> {
        let mut classes: Vec<String> = Vec::new();
        for (case, _) in self.0.0.borrow().values() {
            if let Some(class) = case.case_class.as_ref().filter(|c| !c.is_empty())
                && !classes.contains(class)
            {
                classes.push(class.clone());
            }
        }
        classes
    }

    pub fn has(&self, case_id: &str) -> bool {
        self.0.value(case_id).is_some()
    }

    #[wasm_bindgen(getter)]
    pub fn size(&self) -> usize {
        self.0.0.borrow().len()
    }

    pub fn clear(&self) {
        self.0.0.borrow_mut().clear();
    }

    /// Load the resource of a case.
    #[wasm_bindgen(js_name = getInput)]
    pub fn get_input(&self, case_id: &str) -> js_sys::Promise {
        let definition = self.0.require("Case", case_id);
        future_to_promise(async move {
            let returned = js::call(&definition?, "getInput", &[]).map_err(js::error)?;
            js::settle(returned).await.map_err(js::error)
        })
    }

    #[wasm_bindgen(js_name = getInputs)]
    pub fn get_inputs(&self, case_id: &str) -> Js<JsValue> {
        js::call(&self.0.require("Case", case_id)?, "getInputs", &[]).map_err(js::error)
    }
}

/// Plans and carries out runs. Loaded resources are cached for the life of the executor.
#[wasm_bindgen]
pub struct Executor(Rc<executor::Executor<JsHost>>);

#[wasm_bindgen]
impl Executor {
    #[wasm_bindgen(constructor)]
    pub fn new(config: Option<TsOf<ExecutorConfig>>) -> Js<Executor> {
        let config: ExecutorConfig = optional(config)?;
        executor::Executor::new(config, platform::platform())
            .map(|executor| Self(Rc::new(executor)))
            .map_err(js::error)
    }

    #[wasm_bindgen(getter)]
    pub fn config(&self) -> Js<TsOf<ExecutorConfig>> {
        typed(self.0.config())
    }

    /// Every run of the experiment, subject-major, then case, then repetition.
    pub fn plan(
        &self,
        suts: Vec<SutDefinitionJs>,
        cases: Vec<CaseDefinitionJs>,
    ) -> Js<Vec<TsOf<PlannedRun>>> {
        typed_list(self.0.plan(&host::suts(suts)?, &host::cases(cases)?))
    }

    /// Run `planned`, or the whole plan. The promise resolves to the `ExecutionSummary`.
    pub async fn execute(
        &self,
        suts: Vec<SutDefinitionJs>,
        cases: Vec<CaseDefinitionJs>,
        metrics_extractor: TsOf<shapes::MetricsExtractor>,
        planned: Option<Vec<TsOf<PlannedRun>>>,
        observer: Option<TsOf<shapes::RunObserver>>,
    ) -> Js<TsOf<executor::ExecutionSummary>> {
        let executor = Rc::clone(&self.0);
        let metrics: JsValue = metrics_extractor.into();
        let definitions = Definitions {
            suts: host::suts(suts)?,
            cases: host::cases(cases)?,
            metrics: Rc::new(JsMetrics(
                metrics
                    .dyn_into()
                    .map_err(|_| js::error("metricsExtractor is not a function"))?,
            )),
        };
        let planned: Option<Vec<PlannedRun>> = planned.map(list).transpose()?;
        let observer = JsObserver(observer.map_or(JsValue::UNDEFINED, Into::into));
        let summary = executor
            .execute(&definitions, planned.as_deref(), &observer)
            .await
            .map_err(js::error)?;
        typed(&summary)
    }
}

#[wasm_bindgen(js_name = createExecutor)]
pub fn create_executor(config: Option<TsOf<ExecutorConfig>>) -> Js<Executor> {
    Executor::new(config)
}

/// The commit of the working directory's repository, in Node.
#[wasm_bindgen(js_name = getGitCommit)]
pub fn get_git_commit() -> Option<String> {
    platform::git_commit(None)
}

/// Resource limits for using `share` of this machine (0.75 by default), in Node.
#[wasm_bindgen(js_name = calculateResources)]
pub fn calculate_resources(share: Option<f64>) -> Js<TsOf<resources::ResourceLimits>> {
    let os = js::builtin("node:os").map_err(js::error)?;
    let number = |method: &str| {
        js::call(&os, method, &[])
            .map(|value| value.as_f64().unwrap_or(0.0))
            .map_err(js::error)
    };
    typed(&resources::resource_limits(
        share.unwrap_or(resources::DEFAULT_RESOURCE_SHARE),
        number("availableParallelism")? as usize,
        number("totalmem")? as u64,
        None,
    ))
}

/// How checkpoints are stored.
#[derive(Debug, serde::Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct CheckpointManagerOptions {
    /// The checkpoint file, or with git storage the name of its notes.
    path: String,
    /// `file` by default.
    #[tsify(optional)]
    mode: Option<CheckpointMode>,
    #[tsify(optional)]
    git_root: Option<String>,
    #[tsify(optional)]
    worker_index: Option<usize>,
    #[tsify(optional)]
    total_workers: Option<usize>,
}

/// Records completed runs so that an interrupted experiment can resume. It needs a filesystem, so Node.
#[wasm_bindgen]
pub struct CheckpointManager(Rc<CoreCheckpoints>);

#[wasm_bindgen]
impl CheckpointManager {
    #[wasm_bindgen(constructor)]
    pub fn new(options: TsOf<CheckpointManagerOptions>) -> Js<CheckpointManager> {
        let options: CheckpointManagerOptions = from_js(&options.into())?;
        js::builtin("node:fs").map_err(js::error)?;
        let platform = platform::platform();
        let use_git = match options.mode.unwrap_or(CheckpointMode::File) {
            CheckpointMode::Git => true,
            CheckpointMode::File => false,
            CheckpointMode::Auto => platform::git_commit(options.git_root.as_deref()).is_some(),
        };
        let storage: Rc<dyn CheckpointStorage> = if use_git {
            Rc::new(GitStorage {
                namespace: git_namespace(&options.path),
                root: options.git_root,
            })
        } else {
            Rc::new(FileStorage::new(
                options.path,
                Rc::new(NodeFileSystem),
                Rc::clone(&platform.clock),
                Rc::clone(&platform.logger),
            ))
        };
        let mut manager = CoreCheckpoints::new(storage, &platform);
        if let (Some(index), Some(total)) = (options.worker_index, options.total_workers) {
            manager = manager.for_worker(index, total);
        }
        Ok(Self(Rc::new(manager)))
    }

    #[wasm_bindgen(js_name = getStorageType)]
    pub fn get_storage_type(&self) -> String {
        self.0.storage_kind().to_owned()
    }

    /// Resolves to whether a checkpoint was found.
    pub async fn load(&self) -> bool {
        self.0.load().await
    }

    pub async fn save(&self) {
        self.0.save().await;
    }

    #[wasm_bindgen(js_name = saveIncremental)]
    pub async fn save_incremental(&self, result: TsOf<EvaluationResult>) -> Js<()> {
        let result: EvaluationResult = from_js(&result.into())?;
        self.0.save_incremental(&result).await.map_err(js::error)
    }

    pub fn exists(&self) -> bool {
        self.0.exists()
    }

    #[wasm_bindgen(js_name = isCompleted)]
    pub fn is_completed(&self, run_id: &str) -> bool {
        self.0.is_completed(run_id)
    }

    #[wasm_bindgen(js_name = getResults)]
    pub fn get_results(&self) -> Js<Vec<TsOf<EvaluationResult>>> {
        typed_list(self.0.results())
    }

    #[wasm_bindgen(js_name = getProgress)]
    pub fn get_progress(&self) -> Js<TsOf<crate::executor::checkpoint::CheckpointProgress>> {
        typed(&self.0.progress())
    }

    #[wasm_bindgen(js_name = isStale)]
    pub fn is_stale(
        &self,
        suts: Vec<SutDefinitionJs>,
        cases: Vec<CaseDefinitionJs>,
        config: TsOf<ExecutorConfig>,
        total_runs: usize,
    ) -> Js<bool> {
        let config: ExecutorConfig = from_js(&config.into())?;
        Ok(self.0.is_stale(
            &host::suts(suts)?,
            &host::cases(cases)?,
            &config,
            total_runs,
        ))
    }

    pub fn invalidate(&self) {
        self.0.invalidate();
    }

    #[wasm_bindgen(js_name = initializeEmpty)]
    pub fn initialize_empty(
        &self,
        config_hash: Option<String>,
        total_runs: usize,
        git_commit: Option<String>,
    ) {
        self.0.initialize_empty(config_hash, total_runs, git_commit);
    }

    #[wasm_bindgen(js_name = filterRemaining)]
    pub fn filter_remaining(&self, planned: Vec<TsOf<PlannedRun>>) -> Js<Vec<TsOf<PlannedRun>>> {
        let planned: Vec<PlannedRun> = list(planned)?;
        typed_list(self.0.filter_remaining(&planned))
    }

    #[wasm_bindgen(js_name = mergeResults)]
    pub fn merge_results(&self, results: Vec<TsOf<EvaluationResult>>) -> Js<()> {
        self.0.merge_results(&list::<EvaluationResult>(results)?);
        Ok(())
    }

    /// Merge the shard files into this checkpoint.
    #[wasm_bindgen(js_name = mergeShards)]
    pub async fn merge_shards(&self, shard_paths: Vec<String>) -> Js<TsOf<CheckpointData>> {
        let data = self
            .0
            .merge_shards(Rc::new(NodeFileSystem), &shard_paths)
            .await
            .map_err(js::error)?;
        typed(&data)
    }

    #[wasm_bindgen(js_name = getSummary)]
    pub fn get_summary(&self) -> String {
        self.0.summary()
    }
}

/// A subject that is an external command, in Node.
#[wasm_bindgen]
pub struct BinarySut(Rc<CoreBinarySut>);

#[wasm_bindgen]
impl BinarySut {
    #[wasm_bindgen(constructor)]
    pub fn new(id: &str, config: TsOf<BinarySutConfig>) -> Js<BinarySut> {
        let config: BinarySutConfig = from_js(&config.into())?;
        Ok(Self(Rc::new(CoreBinarySut::new(
            id,
            config,
            Rc::new(NodeProcessRunner),
        ))))
    }

    pub fn run(&self, inputs: TsOf<shapes::Value>) -> js_sys::Promise {
        let sut = Rc::clone(&self.0);
        let inputs: JsValue = inputs.into();
        future_to_promise(async move {
            let inputs = JsHost(inputs).to_json().unwrap_or(Value::Null);
            let output = Sut::<Value>::run(sut.as_ref(), inputs)
                .await
                .map_err(js::error)?;
            to_js(&output)
        })
    }
}

fn check_configuration<E: Evaluator>(
    evaluator: &E,
    config: JsValue,
) -> Js<TsOf<evaluators::ValidationResult>> {
    typed(&evaluator.validate_config(&from_js(&config)?))
}

fn evaluate<E: Evaluator>(
    evaluator: &E,
    config: JsValue,
    input: JsValue,
) -> Js<TsOf<shapes::EvaluationOutput>> {
    let output = evaluator
        .evaluate(
            &from_js(&config)?,
            &from_js(&input)?,
            platform::platform().clock.as_ref(),
        )
        .map_err(js::error)?;
    typed(&output)
}

fn summarize<E: Evaluator>(
    evaluator: &E,
    output: JsValue,
) -> Js<TsOf<evaluators::EvaluationSummary>> {
    typed(&evaluator.summarize(&from_js(&output)?).map_err(js::error)?)
}

macro_rules! built_in {
    ($name:ident, $core:ty, $kind:literal, $input:ty, $summary:literal) => {
        #[doc = $summary]
        #[wasm_bindgen]
        #[derive(Default)]
        pub struct $name($core);

        #[wasm_bindgen]
        impl $name {
            #[wasm_bindgen(constructor)]
            pub fn new() -> Self {
                Self::default()
            }

            #[wasm_bindgen(getter, js_name = type)]
            pub fn evaluation_type(&self) -> String {
                $kind.to_owned()
            }

            #[wasm_bindgen(js_name = validateConfig)]
            pub fn validate_config(
                &self,
                config: TsOf<shapes::Value>,
            ) -> Js<TsOf<evaluators::ValidationResult>> {
                check_configuration(&self.0, config.into())
            }

            pub fn evaluate(
                &self,
                config: TsOf<shapes::Value>,
                input: $input,
            ) -> Js<TsOf<shapes::EvaluationOutput>> {
                evaluate(&self.0, config.into(), input.into())
            }

            pub fn summarize(
                &self,
                output: TsOf<shapes::EvaluationOutput>,
            ) -> Js<TsOf<evaluators::EvaluationSummary>> {
                summarize(&self.0, output.into())
            }
        }
    };
}

built_in!(
    ClaimsEvaluator,
    evaluators::ClaimsEvaluator,
    "claims",
    TsOf<evaluators::EvaluationContext>,
    "Decides registered claims."
);
built_in!(
    MetricsEvaluator,
    evaluators::MetricsEvaluator,
    "metrics",
    TsOf<evaluators::EvaluationContext>,
    "Judges metrics against thresholds, baselines and ranges."
);
built_in!(
    ExploratoryEvaluator,
    evaluators::ExploratoryEvaluator,
    "exploratory",
    TsOf<evaluators::EvaluationContext>,
    "Rankings, comparisons and correlations without hypotheses."
);
built_in!(
    RobustnessEvaluator,
    evaluators::RobustnessEvaluator,
    "robustness",
    Vec<TsOf<EvaluationResult>>,
    "Measures sensitivity to perturbations."
);

/// The fewest observations an interval claim is decided on.
#[wasm_bindgen(js_name = minimumObservations)]
pub fn minimum_observations() -> usize {
    evaluators::MINIMUM_OBSERVATIONS
}

/// Evaluators by type, built-in or written in JavaScript.
#[wasm_bindgen]
#[derive(Default)]
pub struct EvaluatorRegistry(RefCell<IndexMap<String, JsValue>>);

#[wasm_bindgen]
impl EvaluatorRegistry {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    /// Add an evaluator under its `type`, replacing any of that type.
    pub fn register(&self, evaluator: TsOf<shapes::Evaluator>) -> Js<()> {
        let value: JsValue = evaluator.into();
        let kind = js::get(&value, "type")
            .as_string()
            .ok_or_else(|| js::error("an evaluator needs a type"))?;
        for method in ["validateConfig", "evaluate", "summarize"] {
            js::function(&value, method).map_err(js::error)?;
        }
        self.0.borrow_mut().insert(kind, value);
        Ok(())
    }

    #[wasm_bindgen(js_name = registerBuiltIns)]
    pub fn register_built_ins(&self) {
        let built_ins: [JsValue; 4] = [
            ClaimsEvaluator::new().into(),
            RobustnessEvaluator::new().into(),
            MetricsEvaluator::new().into(),
            ExploratoryEvaluator::new().into(),
        ];
        for value in built_ins {
            if let Some(kind) = js::get(&value, "type").as_string() {
                self.0.borrow_mut().insert(kind, value);
            }
        }
    }

    pub fn get(&self, kind: &str) -> Option<TsOf<shapes::Evaluator>> {
        self.0
            .borrow()
            .get(kind)
            .map(|value| value.clone().unchecked_into())
    }

    #[wasm_bindgen(js_name = getOrThrow)]
    pub fn get_or_throw(&self, kind: &str) -> Js<TsOf<shapes::Evaluator>> {
        self.get(kind)
            .ok_or_else(|| js::error(format!("Evaluator not found for type: {kind}")))
    }

    pub fn types(&self) -> Vec<String> {
        self.0.borrow().keys().cloned().collect()
    }

    pub fn has(&self, kind: &str) -> bool {
        self.0.borrow().contains_key(kind)
    }

    pub fn unregister(&self, kind: &str) -> bool {
        self.0.borrow_mut().shift_remove(kind).is_some()
    }

    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    #[wasm_bindgen(getter)]
    pub fn size(&self) -> usize {
        self.0.borrow().len()
    }
}
