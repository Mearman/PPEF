//! Statistics, aggregation, identifiers, validators, perturbations, collection and rendering.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

use crate::aggregation as agg;
use crate::collector::{self, ResultFilter as CoreFilter};
use crate::executor::run_id;
use crate::renderers::{
    ColumnAlign, ColumnSpec, LATEX_CLAIM_STATUS, LatexRendererOptions, RenderOutput, Renderer, Row,
    TableRenderSpec, UNICODE_CLAIM_STATUS,
};
use crate::statistical as stats;
use crate::types::{EvaluationResult, SutRole};
use crate::{robustness, schemas};
use js_sys::{Array, Function, Object};
use serde::Deserialize;
use serde_json::{Value, json};
use tsify::Tsify;
use wasm_bindgen::prelude::*;

use crate::wasm::js::{self, from_js, list, optional, to_js, typed, typed_list};
use crate::wasm::shapes;

type Js<T> = Result<T, JsValue>;
type TsOf<T> = <T as Tsify>::JsType;
type ResultJs = TsOf<EvaluationResult>;
type AggregateJs = TsOf<agg::AggregatedResult>;

/// Options of the bootstrap intervals; absent fields take the defaults.
#[derive(Debug, Default, Deserialize, Tsify)]
pub struct BootstrapOptions {
    #[tsify(optional)]
    level: Option<f64>,
    #[tsify(optional)]
    iterations: Option<usize>,
    #[tsify(optional)]
    seed: Option<f64>,
}

fn bootstrap_options(value: Option<TsOf<BootstrapOptions>>) -> Js<stats::BootstrapOptions> {
    let given: BootstrapOptions = optional(value)?;
    Ok(stats::BootstrapOptions {
        level: given.level.unwrap_or(stats::DEFAULT_CONFIDENCE_LEVEL),
        iterations: given
            .iterations
            .unwrap_or(stats::DEFAULT_BOOTSTRAP_ITERATIONS),
        seed: given.seed.unwrap_or(stats::DEFAULT_BOOTSTRAP_SEED),
    })
}

/// The bias-corrected bootstrap interval of the mean.
#[wasm_bindgen(js_name = bootstrapMeanInterval)]
pub fn bootstrap_mean_interval(
    values: Vec<f64>,
    options: Option<TsOf<BootstrapOptions>>,
) -> Js<TsOf<stats::ConfidenceInterval>> {
    let interval =
        stats::bootstrap_mean_interval(&values, bootstrap_options(options)?).map_err(js::error)?;
    typed(&interval)
}

/// The bootstrap interval of the difference of the means of two independent samples.
#[wasm_bindgen(js_name = bootstrapIndependentDifferenceInterval)]
pub fn bootstrap_independent_difference_interval(
    first: Vec<f64>,
    second: Vec<f64>,
    options: Option<TsOf<BootstrapOptions>>,
) -> Js<TsOf<stats::ConfidenceInterval>> {
    let interval = stats::bootstrap_independent_difference_interval(
        &first,
        &second,
        bootstrap_options(options)?,
    )
    .map_err(js::error)?;
    typed(&interval)
}

#[wasm_bindgen(js_name = mannWhitneyUTest)]
pub fn mann_whitney_u_test(
    first: Vec<f64>,
    second: Vec<f64>,
) -> Js<TsOf<stats::MannWhitneyResult>> {
    typed(&stats::mann_whitney_u_test(&first, &second))
}

#[wasm_bindgen(js_name = wilcoxonSignedRank)]
pub fn wilcoxon_signed_rank(differences: Vec<f64>) -> Js<TsOf<stats::WilcoxonResult>> {
    typed(&stats::wilcoxon_signed_rank(&differences))
}

#[wasm_bindgen(js_name = benjaminiHochberg)]
pub fn benjamini_hochberg(p_values: Vec<f64>, alpha: f64) -> Js<TsOf<stats::BenjaminiHochberg>> {
    typed(&stats::benjamini_hochberg(&p_values, alpha))
}

#[wasm_bindgen(js_name = normalCDF)]
pub fn normal_cdf(z: f64) -> f64 {
    stats::normal_cdf(z)
}

#[wasm_bindgen(js_name = cohensD)]
pub fn cohens_d(first: Vec<f64>, second: Vec<f64>) -> f64 {
    stats::cohens_d(&first, &second)
}

#[wasm_bindgen(js_name = cohensDz)]
pub fn cohens_dz(differences: Vec<f64>) -> Option<f64> {
    stats::cohens_dz(&differences)
}

#[wasm_bindgen(js_name = confidenceInterval)]
pub fn confidence_interval(values: Vec<f64>) -> Js<TsOf<stats::Bounds>> {
    typed(&stats::confidence_interval(&values).map_err(js::error)?)
}

/// The seeded generator behind the resampling.
#[wasm_bindgen]
pub struct Random(stats::Random);

#[wasm_bindgen]
impl Random {
    #[wasm_bindgen(constructor)]
    pub fn new(seed: f64) -> Self {
        Self(stats::create_random(seed))
    }

    /// The next number in [0, 1).
    pub fn next(&mut self) -> f64 {
        f64::from(self.0.next_u32()) / 4_294_967_296.0
    }
}

#[wasm_bindgen(js_name = createRandom)]
pub fn create_random(seed: f64) -> Random {
    Random::new(seed)
}

#[wasm_bindgen(js_name = computeSummaryStats)]
pub fn compute_summary_stats(values: Vec<f64>) -> Js<TsOf<agg::SummaryStats>> {
    typed(&agg::compute_summary_stats(&values))
}

#[wasm_bindgen(js_name = computeSpeedup)]
pub fn compute_speedup(baseline_time: f64, treatment_time: f64) -> f64 {
    agg::compute_speedup(baseline_time, treatment_time)
}

/// The largest speed-up over `[baselineTime, treatmentTime]` pairs.
#[wasm_bindgen(js_name = computeMaxSpeedup)]
pub fn compute_max_speedup(pairs: Vec<Array>) -> f64 {
    let pairs: Vec<(f64, f64)> = pairs
        .iter()
        .map(|pair| {
            let at = |index| pair.get(index).as_f64().unwrap_or(f64::NAN);
            (at(0), at(1))
        })
        .collect();
    agg::compute_max_speedup(&pairs)
}

#[wasm_bindgen(js_name = computeComparison)]
pub fn compute_comparison(
    primary_results: Vec<ResultJs>,
    baseline_results: Vec<ResultJs>,
    metric_name: &str,
) -> Js<TsOf<agg::ComparisonMetrics>> {
    let primary: Vec<EvaluationResult> = list(primary_results)?;
    let baseline: Vec<EvaluationResult> = list(baseline_results)?;
    typed(&agg::compute_comparison(&primary, &baseline, metric_name))
}

#[wasm_bindgen(js_name = computeRankings)]
pub fn compute_rankings(
    results: Vec<ResultJs>,
    metric_name: &str,
    ascending: Option<bool>,
) -> Js<Vec<TsOf<agg::Ranking<'static>>>> {
    let results: Vec<EvaluationResult> = list(results)?;
    typed_list(agg::compute_rankings(
        &results,
        metric_name,
        ascending.unwrap_or(false),
    ))
}

/// Options of `aggregateResults`.
#[derive(Debug, Default, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct AggregationPipelineOptions {
    #[tsify(optional)]
    group_by_case_class: Option<bool>,
    #[tsify(optional)]
    compute_comparisons: Option<bool>,
    #[tsify(optional)]
    primary_sut: Option<String>,
    #[tsify(optional)]
    baseline_suts: Option<Vec<String>>,
    #[tsify(optional)]
    metrics: Option<Vec<String>>,
}

#[wasm_bindgen(js_name = aggregateResults)]
pub fn aggregate_results(
    results: Vec<ResultJs>,
    options: Option<TsOf<AggregationPipelineOptions>>,
) -> Js<Vec<AggregateJs>> {
    let results: Vec<EvaluationResult> = list(results)?;
    let given: AggregationPipelineOptions = optional(options)?;
    let defaults = agg::AggregationPipelineOptions::default();
    let options = agg::AggregationPipelineOptions {
        group_by_case_class: given
            .group_by_case_class
            .unwrap_or(defaults.group_by_case_class),
        compute_comparisons: given
            .compute_comparisons
            .unwrap_or(defaults.compute_comparisons),
        primary_sut: given.primary_sut,
        baseline_suts: given.baseline_suts,
        metrics: given.metrics,
    };
    typed_list(agg::aggregate_results(&results, &options))
}

#[wasm_bindgen(js_name = createAggregationOutput)]
pub fn create_aggregation_output(
    aggregates: Vec<AggregateJs>,
    results: Vec<ResultJs>,
) -> Js<TsOf<agg::AggregationOutput>> {
    let timestamp = String::from(js_sys::Date::new_0().to_iso_string());
    typed(&agg::create_aggregation_output(
        list(aggregates)?,
        &list::<EvaluationResult>(results)?,
        timestamp,
    ))
}

/// The RFC 8785 canonical JSON text of a value.
#[wasm_bindgen]
pub fn canonicalize(value: TsOf<shapes::Value>) -> Js<String> {
    Ok(crate::json::canonicalize(&from_js(&value.into())?))
}

#[wasm_bindgen(js_name = generateRunId)]
pub fn generate_run_id(inputs: TsOf<run_id::RunIdInputs>) -> Js<String> {
    Ok(run_id::generate_run_id(&from_js(&inputs.into())?))
}

#[wasm_bindgen(js_name = generateConfigHash)]
pub fn generate_config_hash(config: TsOf<shapes::JsonObject>) -> Js<String> {
    Ok(run_id::generate_config_hash(&from_js(&config.into())?))
}

#[wasm_bindgen(js_name = validateRunId)]
pub fn validate_run_id(id: &str, inputs: TsOf<run_id::RunIdInputs>) -> Js<bool> {
    Ok(run_id::validate_run_id(id, &from_js(&inputs.into())?))
}

#[wasm_bindgen(js_name = parseRunId)]
pub fn parse_run_id(id: &str) -> Js<TsOf<run_id::ParsedRunId>> {
    typed(&run_id::parse_run_id(id))
}

#[wasm_bindgen(js_name = validateResult)]
pub fn validate_result(result: TsOf<shapes::Value>) -> Js<TsOf<collector::SchemaValidation>> {
    typed(&collector::validate_result(&from_js(&result.into())?))
}

#[wasm_bindgen(js_name = validateCase)]
pub fn validate_case(
    evaluation_case: TsOf<shapes::Value>,
) -> Js<TsOf<collector::SchemaValidation>> {
    typed(&collector::validate_case(&from_js(
        &evaluation_case.into(),
    )?))
}

#[wasm_bindgen(js_name = validateSutRegistration)]
pub fn validate_sut_registration(
    registration: TsOf<shapes::Value>,
) -> Js<TsOf<collector::SchemaValidation>> {
    typed(&collector::validate_sut_registration(&from_js(
        &registration.into(),
    )?))
}

/// Freeze an object and everything it holds, and return it.
#[wasm_bindgen(js_name = deepFreeze)]
pub fn deep_freeze(value: Object) -> Object {
    for property in Object::values(&value).iter() {
        if property.is_object() && !Object::is_frozen(property.unchecked_ref::<Object>()) {
            deep_freeze(property.unchecked_into());
        }
    }
    Object::freeze(&value);
    value
}

/// The published JSON Schema of the interchange format.
#[wasm_bindgen(js_name = ppefSchema)]
pub fn ppef_schema() -> Js<TsOf<shapes::JsonObject>> {
    typed(&schemas::ppef_schema())
}

/// The outcome of `JsonSchemaValidator.validate`.
#[derive(Debug, serde::Serialize, Tsify)]
pub struct SchemaValidationResult {
    valid: bool,
    /// One `path: message` entry per violation.
    errors: Vec<String>,
}

/// A compiled JSON Schema.
#[wasm_bindgen]
pub struct JsonSchemaValidator(Box<dyn crate::executor::SchemaValidator>);

#[wasm_bindgen]
impl JsonSchemaValidator {
    #[wasm_bindgen(constructor)]
    pub fn new(json_schema: TsOf<shapes::JsonObject>) -> Js<JsonSchemaValidator> {
        use crate::executor::SchemaCompiler;
        schemas::JsonSchemaCompiler
            .compile(&from_js(&json_schema.into())?)
            .map(JsonSchemaValidator)
            .map_err(js::error)
    }

    pub fn validate(&self, data: TsOf<shapes::Value>) -> Js<TsOf<SchemaValidationResult>> {
        let errors = self.0.validate(&from_js(&data.into())?);
        typed(&SchemaValidationResult {
            valid: errors.is_empty(),
            errors,
        })
    }
}

#[wasm_bindgen(js_name = createValidator)]
pub fn create_validator(json_schema: TsOf<shapes::JsonObject>) -> Js<JsonSchemaValidator> {
    JsonSchemaValidator::new(json_schema)
}

/// A modification of a case's inputs.
#[wasm_bindgen]
pub struct Perturbation(robustness::Perturbation);

#[wasm_bindgen]
impl Perturbation {
    #[wasm_bindgen(getter)]
    pub fn id(&self) -> String {
        self.0.id.to_owned()
    }

    #[wasm_bindgen(getter)]
    pub fn name(&self) -> String {
        self.0.name.to_owned()
    }

    #[wasm_bindgen(getter)]
    pub fn description(&self) -> String {
        self.0.description.to_owned()
    }

    #[wasm_bindgen(getter, js_name = type)]
    pub fn kind(&self) -> Js<TsOf<robustness::PerturbationKind>> {
        typed(&self.0.kind)
    }

    /// The fraction of the data affected, when the perturbation records one.
    #[wasm_bindgen(getter)]
    pub fn intensity(&self) -> Option<f64> {
        self.0.intensity
    }

    pub fn apply(
        &self,
        evaluation_case: TsOf<crate::types::EvaluationCase>,
        seed: Option<f64>,
    ) -> Js<TsOf<crate::types::EvaluationCase>> {
        typed(&self.0.apply(&from_js(&evaluation_case.into())?, seed))
    }
}

#[wasm_bindgen(js_name = getPerturbation)]
pub fn get_perturbation(id: &str) -> Option<Perturbation> {
    robustness::get_perturbation(id).map(Perturbation)
}

#[wasm_bindgen(js_name = createPerturbation)]
pub fn create_perturbation(config: TsOf<robustness::PerturbationConfig>) -> Js<Perturbation> {
    robustness::create_perturbation(&from_js(&config.into())?)
        .map(Perturbation)
        .map_err(js::error)
}

#[wasm_bindgen]
pub fn perturbations() -> Vec<Perturbation> {
    ["edge-removal", "seed-shift", "node-removal", "weight-noise"]
        .iter()
        .filter_map(|id| get_perturbation(id))
        .collect()
}

/// Collects, validates and queries results.
#[wasm_bindgen]
#[derive(Default)]
pub struct ResultCollector(RefCell<collector::ResultCollector>);

#[wasm_bindgen]
impl ResultCollector {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record(&self, result: ResultJs) -> Js<()> {
        let result = from_js(&result.into())?;
        self.0.borrow_mut().record(result).map_err(js::error)
    }

    #[wasm_bindgen(js_name = recordBatch)]
    pub fn record_batch(&self, results: Vec<ResultJs>) -> Js<()> {
        for result in results {
            self.record(result)?;
        }
        Ok(())
    }

    pub fn validate(&self, result: ResultJs) -> Js<Vec<TsOf<collector::ValidationError>>> {
        typed_list(self.0.borrow().validate(&from_js(&result.into())?))
    }

    pub fn query(&self, filter: Option<TsOf<shapes::ResultFilter>>) -> Js<Vec<ResultJs>> {
        let filter: JsValue = filter.map_or(JsValue::UNDEFINED, Into::into);
        let text = |name: &str| js::get(&filter, name).as_string();
        let predicate = js::function(&filter, "predicate").ok();
        let sut_role: Option<SutRole> = text("sutRole")
            .map(|role| from_js(&role.into()))
            .transpose()?;
        let thrown = Rc::new(RefCell::new(None));
        let failure = Rc::clone(&thrown);
        let core = CoreFilter {
            sut: text("sut"),
            sut_role,
            case_id: text("caseId"),
            case_class: text("caseClass"),
            valid: js::get(&filter, "valid").as_bool(),
            has_metric: text("hasMetric"),
            predicate: predicate.map(|predicate| {
                Box::new(move |result: &EvaluationResult| {
                    match to_js(result).and_then(|r| predicate.call1(&JsValue::UNDEFINED, &r)) {
                        Ok(kept) => kept.is_truthy(),
                        Err(error) => {
                            failure.borrow_mut().get_or_insert(error);
                            false
                        }
                    }
                }) as Box<dyn Fn(&EvaluationResult) -> bool>
            }),
        };
        let found = typed_list(self.0.borrow().query(&core))?;
        match thrown.take() {
            Some(error) => Err(error),
            None => Ok(found),
        }
    }

    #[wasm_bindgen(js_name = getBySut)]
    pub fn get_by_sut(&self, sut_id: &str) -> Js<Vec<ResultJs>> {
        typed_list(self.0.borrow().get_by_sut(sut_id))
    }

    #[wasm_bindgen(js_name = getByCaseClass)]
    pub fn get_by_case_class(&self, case_class: &str) -> Js<Vec<ResultJs>> {
        typed_list(self.0.borrow().get_by_case_class(case_class))
    }

    #[wasm_bindgen(js_name = getUniqueSuts)]
    pub fn get_unique_suts(&self) -> Vec<String> {
        self.0.borrow().get_unique_suts()
    }

    #[wasm_bindgen(js_name = getUniqueCaseClasses)]
    pub fn get_unique_case_classes(&self) -> Vec<String> {
        self.0.borrow().get_unique_case_classes()
    }

    #[wasm_bindgen(js_name = getUniqueMetrics)]
    pub fn get_unique_metrics(&self) -> Vec<String> {
        self.0.borrow().get_unique_metrics()
    }

    #[wasm_bindgen(js_name = getAll)]
    pub fn get_all(&self) -> Js<Vec<ResultJs>> {
        typed_list(self.0.borrow().get_all())
    }

    #[wasm_bindgen(getter)]
    pub fn count(&self) -> usize {
        self.0.borrow().count()
    }

    #[wasm_bindgen(getter, js_name = isEmpty)]
    pub fn is_empty(&self) -> bool {
        self.0.borrow().is_empty()
    }

    pub fn clear(&self) {
        self.0.borrow_mut().clear();
    }

    pub fn serialize(
        &self,
        metadata: Option<TsOf<shapes::JsonObject>>,
    ) -> Js<TsOf<crate::types::ResultBatch>> {
        let collector = self.0.borrow();
        typed(&crate::types::ResultBatch {
            version: "1.0.0".to_owned(),
            timestamp: String::from(js_sys::Date::new_0().to_iso_string()),
            results: collector.get_all().to_vec(),
            metadata: metadata.map(|m| from_js(&m.into())).transpose()?,
        })
    }

    pub fn load(&self, batch: TsOf<crate::types::ResultBatch>, append: Option<bool>) -> Js<()> {
        let batch = from_js(&batch.into())?;
        self.0
            .borrow_mut()
            .load(batch, append.unwrap_or(false))
            .map_err(js::error)
    }

    #[wasm_bindgen(js_name = extractMetric)]
    pub fn extract_metric(&self, metric_name: &str) -> Js<Vec<TsOf<collector::MetricSample>>> {
        typed_list(self.0.borrow().extract_metric(metric_name))
    }

    #[wasm_bindgen(js_name = getMetricValues)]
    pub fn get_metric_values(&self, sut_id: &str, metric_name: &str) -> Vec<f64> {
        self.0.borrow().get_metric_values(sut_id, metric_name)
    }
}

/// Options of the LaTeX renderer.
#[derive(Debug, Default, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct LaTeXRendererOptions {
    #[tsify(optional)]
    claim_status: Option<ClaimSymbols>,
    #[tsify(optional)]
    booktabs: Option<bool>,
    #[tsify(optional)]
    default_decimals: Option<usize>,
}

/// The symbol written for each claim status.
#[derive(Debug, Deserialize, serde::Serialize, Tsify)]
pub struct ClaimSymbols {
    satisfied: String,
    violated: String,
    inconclusive: String,
    pending: String,
}

fn symbols(status: &crate::renderers::ClaimStatusDisplay) -> Js<TsOf<ClaimSymbols>> {
    typed(&ClaimSymbols {
        satisfied: status.satisfied.to_string(),
        violated: status.violated.to_string(),
        inconclusive: status.inconclusive.to_string(),
        pending: status.pending.to_string(),
    })
}

#[wasm_bindgen(js_name = latexClaimStatus)]
pub fn latex_claim_status() -> Js<TsOf<ClaimSymbols>> {
    symbols(&LATEX_CLAIM_STATUS)
}

#[wasm_bindgen(js_name = unicodeClaimStatus)]
pub fn unicode_claim_status() -> Js<TsOf<ClaimSymbols>> {
    symbols(&UNICODE_CLAIM_STATUS)
}

#[wasm_bindgen(js_name = escapeLatex)]
pub fn escape_latex(text: &str) -> String {
    crate::renderers::escape_latex(text)
}

/// The first error thrown by a callback of a table specification.
#[derive(Clone, Default)]
struct Thrown(Rc<RefCell<Option<JsValue>>>);

impl Thrown {
    fn call(&self, function: &Function, arguments: &[Js<JsValue>]) -> JsValue {
        let outcome = arguments
            .iter()
            .cloned()
            .collect::<Js<Array>>()
            .and_then(|list| js_sys::Reflect::apply(function, &JsValue::UNDEFINED, &list));
        outcome.unwrap_or_else(|error| {
            self.0.borrow_mut().get_or_insert(error);
            JsValue::UNDEFINED
        })
    }
}

fn table_spec(spec: &JsValue, thrown: &Thrown) -> Js<TableRenderSpec> {
    let text = |target: &JsValue, name: &str| js::get(target, name).as_string().unwrap_or_default();
    let columns: Array = js::get(spec, "columns")
        .dyn_into()
        .map_err(|_| js::error("columns is not an array"))?;
    let columns = columns
        .iter()
        .map(|column| {
            let format = js::function(&column, "format").ok().map(|format| {
                let thrown = thrown.clone();
                Box::new(move |value: Option<&Value>| {
                    let value = value.map_or(Ok(JsValue::UNDEFINED), to_js);
                    thrown
                        .call(&format, &[value])
                        .as_string()
                        .unwrap_or_default()
                }) as crate::renderers::CellFormat
            });
            ColumnSpec {
                key: text(&column, "key"),
                header: text(&column, "header"),
                align: match text(&column, "align").as_str() {
                    "right" => ColumnAlign::Right,
                    "center" => ColumnAlign::Centre,
                    _ => ColumnAlign::Left,
                },
                format,
                bold: js::get(&column, "bold").is_truthy(),
                sortable: js::get(&column, "sortable").is_truthy(),
            }
        })
        .collect();
    let extract = js::function(spec, "extractData").map_err(js::error)?;
    let failure = thrown.clone();
    let extract_data = Box::new(move |aggregates: &[agg::AggregatedResult]| {
        let rows = failure.call(&extract, &[to_js(aggregates)]);
        from_js::<Vec<Row>>(&rows).unwrap_or_else(|error| {
            failure.0.borrow_mut().get_or_insert(error);
            Vec::new()
        })
    });
    let sort = js::function(spec, "sortData").ok().map(|order| {
        let thrown = thrown.clone();
        Box::new(move |a: &Row, b: &Row| {
            thrown
                .call(&order, &[to_js(a), to_js(b)])
                .as_f64()
                .and_then(|n| n.partial_cmp(&0.0))
                .unwrap_or(Ordering::Equal)
        }) as crate::renderers::RowOrder
    });
    let placeholders = js::get(spec, "captionPlaceholders");
    let caption_placeholders = placeholders
        .dyn_ref::<Object>()
        .map(Object::keys)
        .into_iter()
        .flat_map(|keys| keys.iter().collect::<Vec<_>>())
        .filter_map(|key| {
            let name = key.as_string()?;
            let value = js::function(&placeholders, &name).ok()?;
            let thrown = thrown.clone();
            let placeholder = Box::new(move |aggregates: &[agg::AggregatedResult]| {
                thrown
                    .call(&value, &[to_js(aggregates)])
                    .as_string()
                    .unwrap_or_default()
            }) as crate::renderers::CaptionPlaceholder;
            Some((name, placeholder))
        })
        .collect();
    Ok(TableRenderSpec {
        id: text(spec, "id"),
        filename: text(spec, "filename"),
        label: text(spec, "label"),
        caption: text(spec, "caption"),
        columns,
        extract_data,
        filter: None,
        sort,
        caption_placeholders,
    })
}

/// Renders aggregates and evaluation outputs as LaTeX tables.
#[wasm_bindgen]
pub struct LaTeXRenderer(crate::renderers::LatexRenderer);

#[wasm_bindgen]
impl LaTeXRenderer {
    #[wasm_bindgen(constructor)]
    pub fn new(options: Option<TsOf<LaTeXRendererOptions>>) -> Js<LaTeXRenderer> {
        let given: LaTeXRendererOptions = optional(options)?;
        let defaults = LatexRendererOptions::default();
        Ok(Self(crate::renderers::LatexRenderer::new(
            LatexRendererOptions {
                claim_status: given.claim_status.map_or(defaults.claim_status, |symbols| {
                    Some(crate::renderers::ClaimStatusDisplay {
                        satisfied: symbols.satisfied.into(),
                        violated: symbols.violated.into(),
                        inconclusive: symbols.inconclusive.into(),
                        pending: symbols.pending.into(),
                    })
                }),
                booktabs: given.booktabs.unwrap_or(defaults.booktabs),
                default_decimals: given.default_decimals.unwrap_or(defaults.default_decimals),
            },
        )))
    }

    #[wasm_bindgen(js_name = renderTable)]
    pub fn render_table(
        &self,
        aggregates: Vec<AggregateJs>,
        spec: TsOf<shapes::TableRenderSpec>,
    ) -> Js<TsOf<RenderOutput>> {
        let thrown = Thrown::default();
        let spec = table_spec(&spec.into(), &thrown)?;
        let output = self
            .0
            .render_table(&list::<agg::AggregatedResult>(aggregates)?, &spec);
        if let Some(error) = thrown.0.take() {
            return Err(error);
        }
        typed(&output.map_err(js::error)?)
    }

    #[wasm_bindgen(js_name = renderAll)]
    pub fn render_all(
        &self,
        aggregates: Vec<AggregateJs>,
        specs: Vec<TsOf<shapes::TableRenderSpec>>,
    ) -> Js<Vec<TsOf<RenderOutput>>> {
        specs
            .into_iter()
            .map(|spec| {
                let aggregates = aggregates
                    .iter()
                    .map(|a| JsValue::from(a.clone()).unchecked_into())
                    .collect();
                self.render_table(aggregates, spec)
            })
            .collect()
    }

    #[wasm_bindgen(js_name = renderEvaluation)]
    pub fn render_evaluation(
        &self,
        evaluation: TsOf<shapes::EvaluationOutput>,
    ) -> Js<TsOf<RenderOutput>> {
        let evaluation = from_js(&evaluation.into())?;
        typed(&self.0.render_evaluation(&evaluation).map_err(js::error)?)
    }

    #[wasm_bindgen(js_name = renderClaimSummary)]
    pub fn render_claim_summary(
        &self,
        evaluations: TsOf<shapes::ClaimEvaluations>,
    ) -> Js<TsOf<RenderOutput>> {
        let evaluations: Value = from_js(&evaluations.into())?;
        let evaluation = json!({"type": "claims", "data": {"evaluations": evaluations}});
        typed(&self.0.render_evaluation(&evaluation).map_err(js::error)?)
    }

    #[wasm_bindgen(js_name = formatNumber)]
    pub fn format_number(&self, n: f64, decimals: Option<usize>) -> Js<String> {
        self.0.format_number(n, decimals).map_err(js::error)
    }

    #[wasm_bindgen(js_name = formatSpeedup)]
    pub fn format_speedup(&self, ratio: f64) -> String {
        self.0.format_speedup(ratio)
    }

    #[wasm_bindgen(js_name = formatPercentage)]
    pub fn format_percentage(&self, n: f64) -> String {
        self.0.format_percentage(n)
    }
}

#[wasm_bindgen(js_name = createLatexRenderer)]
pub fn create_latex_renderer(options: Option<TsOf<LaTeXRendererOptions>>) -> Js<LaTeXRenderer> {
    LaTeXRenderer::new(options)
}
