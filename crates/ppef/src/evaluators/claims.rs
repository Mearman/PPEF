//! Decides registered claims from raw evaluation results.
//!
//! A claim whose runs have not been made is pending. Otherwise the runs in its scope give one observation per case, and an interval claim is satisfied when the bias-corrected bootstrap interval of the mean (paired difference, or value) lies wholly beyond the threshold in the asserted direction, violated when it lies wholly on the other side, and inconclusive when it overlaps the threshold or there are too few observations. The significance test, its Benjamini-Hochberg correction and the effect size are reported beside the outcome and never decide it.

use std::collections::HashSet;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::comparison::{Correctable, compare_observations, correct_families};
use super::observations::runs_of;
use super::types::{
    EvaluationContext, EvaluationOutput, EvaluationSummary, Evaluator, EvaluatorError,
    OutputMetadata, ValidationResult, field, shaped, truthy,
};
use crate::aggregation::{in_case_order, values_by_case};
use crate::claims::{
    ClaimEvaluation, ClaimEvaluationSummary, ClaimEvidence, ClaimSetting, ClaimStatus, ClaimTotals,
    ComparisonDirection, EvaluationClaim, IntervalClaim, Pairing, PointClaim, SecondaryOutcome,
    SettingEvaluation, StatusTallies,
};
use crate::executor::platform::Clock;
use crate::statistical::{
    BootstrapOptions, ConfidenceInterval, DEFAULT_BOOTSTRAP_ITERATIONS, DEFAULT_BOOTSTRAP_SEED,
    bootstrap_mean_interval, ecmascript, mean,
};
use crate::types::EvaluationResult;

/// Fewest observations from which an interval claim can be decided.
pub const MINIMUM_OBSERVATIONS: usize = 5;

const DEFAULT_SIGNIFICANCE: f64 = 0.05;
const VERSION: &str = "2.0.0";

/// Configuration of the claims evaluator.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
#[cfg_attr(
    feature = "wasm",
    derive(tsify::Tsify),
    tsify(hashmap_as_object, missing_as_null)
)]
pub struct ClaimsEvaluatorConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<crate::json::JsonObject>,
    /// The `$schema` of a configuration file, for editors.
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    pub claims: Vec<EvaluationClaim>,
    /// Primary level for claims that state none (default 0.05).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub significance_level: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub secondary_significance_level: Option<f64>,
    /// Bootstrap resamples (default 10000).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub iterations: Option<f64>,
    /// Bootstrap seed (default 42).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seed: Option<f64>,
    /// Fewest observations that decide an interval claim (default and floor 5).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_observations: Option<f64>,
}

impl ClaimsEvaluatorConfig {
    fn bootstrap(&self, level: f64) -> BootstrapOptions {
        BootstrapOptions {
            level,
            // A fractional count runs the loop once more, as `index < iterations` does.
            iterations: self
                .iterations
                .map_or(DEFAULT_BOOTSTRAP_ITERATIONS, |i| i.ceil() as usize),
            seed: self.seed.unwrap_or(DEFAULT_BOOTSTRAP_SEED),
        }
    }
}

fn is_level(value: f64) -> bool {
    value > 0.0 && value < 1.0
}

/// A number as JavaScript compares it: `null` is 0 and anything else that is not a number never satisfies a comparison.
fn number(value: &Value) -> f64 {
    match value {
        Value::Null => 0.0,
        other => other.as_f64().unwrap_or(f64::NAN),
    }
}

fn level_error(value: Option<&Value>) -> bool {
    value.is_some_and(|v| !is_level(number(v)))
}

fn distinct_setting_ids(settings: &[Value]) -> usize {
    settings
        .iter()
        .map(|s| s.get("settingId").map(Value::to_string))
        .collect::<HashSet<_>>()
        .len()
}

fn validate_claim(claim: &Value, prefix: &str, errors: &mut Vec<String>) {
    let text = |key: &str| claim.get(key).and_then(Value::as_str);
    let mut require = |ok: bool, message: &str| {
        if !ok {
            errors.push(format!("{prefix}: {message}"));
        }
    };
    require(truthy(claim.get("claimId")), "claimId is required");
    require(truthy(claim.get("description")), "description is required");
    require(
        matches!(
            text("scope"),
            Some("global" | "caseClass" | "parameterRange" | "localStructure")
        ),
        "scope must be a valid ValidityScope",
    );
    if text("kind") == Some("documented") {
        let uncited = claim
            .pointer("/documentation/citations")
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty);
        require(
            !uncited,
            "a documented comparison needs at least one citation",
        );
        return;
    }

    require(truthy(claim.get("sut")), "sut is required");
    require(truthy(claim.get("metric")), "metric is required");
    require(
        matches!(text("direction"), Some("greater" | "less")),
        "direction must be 'greater' or 'less'",
    );
    require(
        claim.get("threshold").is_none_or(Value::is_number),
        "threshold must be a number",
    );
    if let Some(settings) = claim.get("settings").and_then(Value::as_array) {
        require(!settings.is_empty(), "settings must not be empty");
        require(
            distinct_setting_ids(settings) >= settings.len(),
            "settingId values must be distinct",
        );
    }
    if text("kind") == Some("point") {
        return;
    }
    for level in ["significanceLevel", "secondarySignificanceLevel"] {
        require(
            !level_error(claim.get(level)),
            "significance levels must lie strictly between 0 and 1",
        );
    }
    require(
        text("pairing") != Some("independent") || truthy(claim.get("pairingRationale")),
        "independent samples need a pairingRationale",
    );
}

/// A claim whose scope is narrower than global while nothing selects its runs.
fn unselected_scope(claim: &Value, prefix: &str) -> Option<String> {
    let scope = claim.get("scope").and_then(Value::as_str);
    if claim.get("kind").and_then(Value::as_str) == Some("documented") || scope == Some("global") {
        return None;
    }
    let present = |v: &Value, key: &str| v.get(key).is_some_and(|x| !x.is_null());
    let settings = claim.get("settings").and_then(Value::as_array);
    let selects = std::iter::once(claim)
        .chain(settings.into_iter().flatten())
        .any(|s| present(s, "scopeConstraints") || present(s, "parameterRanges"));
    let scope = scope.unwrap_or("undefined");
    (!selects).then(|| {
        format!(
            "{prefix}: scope is {scope} but no scopeConstraints or parameterRanges select runs, so it is decided on all cases"
        )
    })
}

/// A decided claim or setting, with the comparison its family correction needs.
struct Judgement {
    status: ClaimStatus,
    evidence: ClaimEvidence,
    reason: Option<String>,
    correctable: Option<Correctable>,
}

impl Judgement {
    fn new(status: ClaimStatus, evidence: ClaimEvidence, reason: Option<String>) -> Self {
        Self {
            status,
            evidence,
            reason,
            correctable: None,
        }
    }
}

fn case_count(runs: &[&EvaluationResult]) -> usize {
    runs.iter()
        .map(|r| r.run.case_id.as_str())
        .collect::<HashSet<_>>()
        .len()
}

/// The count of cases that have runs but no observation, omitted when there are none.
fn excluded(cases: usize, used: usize) -> Option<usize> {
    cases.checked_sub(used).filter(|count| *count > 0)
}

fn interval_status(
    interval: ConfidenceInterval,
    threshold: f64,
    direction: ComparisonDirection,
) -> ClaimStatus {
    let above = interval.lower > threshold;
    let below = interval.upper < threshold;
    if !above && !below {
        ClaimStatus::Inconclusive
    } else if above == (direction == ComparisonDirection::Greater) {
        ClaimStatus::Satisfied
    } else {
        ClaimStatus::Violated
    }
}

fn judge_point(claim: &PointClaim, sut: &str, runs: &[&EvaluationResult]) -> Judgement {
    let metric = &claim.measured.metric;
    if runs.is_empty() {
        return Judgement::new(
            ClaimStatus::Pending,
            ClaimEvidence::default(),
            Some(format!("No runs of {sut} in scope")),
        );
    }
    let values = in_case_order(&values_by_case(runs.iter().copied(), metric), None);
    let mut evidence = ClaimEvidence {
        n: values.len(),
        excluded_cases: excluded(case_count(runs), values.len()),
        ..ClaimEvidence::default()
    };
    if values.is_empty() {
        let reason = format!("No run of {sut} has a value of {metric}");
        return Judgement::new(ClaimStatus::Inconclusive, evidence, Some(reason));
    }
    let measured = mean(&values);
    evidence.primary_value = Some(measured);
    // Nothing lies beyond an absent reference
    let threshold = claim.threshold.unwrap_or(f64::NAN);
    let beyond = match claim.measured.direction {
        ComparisonDirection::Greater => measured > threshold,
        ComparisonDirection::Less => measured < threshold,
    };
    let status = if beyond {
        ClaimStatus::Satisfied
    } else {
        ClaimStatus::Violated
    };
    Judgement::new(status, evidence, None)
}

fn judge_interval(
    claim: &IntervalClaim,
    config: &ClaimsEvaluatorConfig,
    sut: &str,
    runs: &[&EvaluationResult],
    baseline: Option<(&str, Vec<&EvaluationResult>)>,
) -> Result<Judgement, EvaluatorError> {
    let metric = &claim.measured.metric;
    let mut missing = Vec::new();
    if runs.is_empty() {
        missing.push(sut);
    }
    if let Some((id, baseline_runs)) = &baseline
        && baseline_runs.is_empty()
    {
        missing.push(id);
    }
    if !missing.is_empty() {
        return Ok(Judgement::new(
            ClaimStatus::Pending,
            ClaimEvidence::default(),
            Some(format!("No runs of {} in scope", missing.join(" or "))),
        ));
    }

    let alpha = claim
        .significance_level
        .or(config.significance_level)
        .unwrap_or(DEFAULT_SIGNIFICANCE);
    let secondary_alpha = claim
        .secondary_significance_level
        .or(config.secondary_significance_level);
    let minimum = config
        .min_observations
        .unwrap_or(MINIMUM_OBSERVATIONS as f64);
    let threshold = claim.threshold.unwrap_or(0.0);
    let pairing = claim.pairing.unwrap_or_default();
    let primary_values = values_by_case(runs.iter().copied(), metric);
    let baseline_values = baseline
        .as_ref()
        .map(|(_, runs)| values_by_case(runs.iter().copied(), metric));

    let infer_at = |level: f64| -> Result<ClaimEvidence, EvaluatorError> {
        let options = config.bootstrap(level);
        let Some(baseline_values) = &baseline_values else {
            let values = in_case_order(&primary_values, None);
            if values.is_empty() {
                return Ok(ClaimEvidence::default());
            }
            let interval = bootstrap_mean_interval(&values, options)?;
            return Ok(ClaimEvidence {
                n: values.len(),
                primary_value: Some(mean(&values)),
                interval: Some(interval),
                ..ClaimEvidence::default()
            });
        };
        let comparison = compare_observations(&primary_values, baseline_values, pairing, options)?;
        let sides = comparison.primary_value.zip(comparison.baseline_value);
        Ok(ClaimEvidence {
            n: comparison.n,
            test: Some(comparison.test),
            primary_value: comparison.primary_value,
            baseline_value: comparison.baseline_value,
            interval: comparison.interval,
            p_value: comparison.p_value,
            effect_size: comparison.effect_size,
            delta: sides.map(|(a, b)| a - b),
            ratio: sides.filter(|(_, b)| *b != 0.0).map(|(a, b)| a / b),
            ..ClaimEvidence::default()
        })
    };

    let mut evidence = infer_at(1.0 - alpha)?;
    let interval = evidence.interval;
    // Independent samples share no cases, so each side is counted on its own
    let independent = pairing == Pairing::Independent;
    let cases = match &baseline {
        Some((_, baseline_runs)) if independent => case_count(runs) + case_count(baseline_runs),
        Some((_, baseline_runs)) => {
            let all: Vec<&EvaluationResult> = runs.iter().chain(baseline_runs).copied().collect();
            case_count(&all)
        }
        None => case_count(runs),
    };
    let used = match &baseline_values {
        Some(values) if independent => primary_values.len() + values.len(),
        _ => evidence.n,
    };
    evidence.excluded_cases = excluded(cases, used);
    let enough = evidence.n as f64 >= minimum;
    let status_at = |candidate: Option<ConfidenceInterval>| match candidate {
        Some(candidate) if enough => {
            interval_status(candidate, threshold, claim.measured.direction)
        }
        _ => ClaimStatus::Inconclusive,
    };

    if let Some(secondary_alpha) = secondary_alpha
        && interval.is_some()
        && let Some(secondary) = infer_at(1.0 - secondary_alpha)?.interval
    {
        evidence.secondary = Some(SecondaryOutcome {
            interval: secondary,
            status: status_at(Some(secondary)),
        });
    }

    let status = status_at(interval);
    let reason = if !enough {
        Some(format!(
            "{} observations, fewer than {}",
            evidence.n,
            ecmascript::number_to_string(minimum)
        ))
    } else {
        (status == ClaimStatus::Inconclusive)
            .then(|| "The confidence interval overlaps the threshold".to_owned())
    };
    // Too few observations to decide also keeps a comparison out of its correction family
    let correctable =
        interval
            .filter(|_| enough)
            .zip(evidence.p_value)
            .map(|(interval, p_value)| Correctable {
                family: claim.family.clone().unwrap_or_else(|| metric.clone()),
                alpha,
                p_value,
                interval,
            });
    Ok(Judgement {
        status,
        evidence,
        reason,
        correctable,
    })
}

/// Where the corrected p-value of a comparison belongs.
#[derive(Clone, Copy)]
struct Slot {
    claim: usize,
    setting: Option<usize>,
}

/// Evaluates registered claims against raw results.
#[derive(Debug, Clone, Copy, Default)]
pub struct ClaimsEvaluator;

impl ClaimsEvaluator {
    /// Validate a configuration in its JSON form, as written by a user.
    pub fn validate_json(config: &Value) -> ValidationResult {
        let mut errors = Vec::new();
        let mut warnings = Vec::new();
        let Some(claims) = config.get("claims").and_then(Value::as_array) else {
            // Unlike every other outcome, this one carries the empty warnings list
            return ValidationResult {
                valid: false,
                errors: Some(vec!["claims must be an array".to_owned()]),
                warnings: Some(warnings),
            };
        };
        if claims.is_empty() {
            warnings.push("No claims provided - evaluation will produce empty results".to_owned());
        }
        let minimum = config.get("minObservations");
        if minimum.is_some_and(|v| number(v) < MINIMUM_OBSERVATIONS as f64) {
            errors.push(format!(
                "minObservations must be at least {MINIMUM_OBSERVATIONS}"
            ));
        }
        if let Some(iterations) = config.get("iterations") {
            let at_least_one = number(iterations) >= 1.0;
            if !at_least_one {
                errors.push("iterations must be at least 1".to_owned());
            }
        }
        for level in ["significanceLevel", "secondarySignificanceLevel"] {
            if level_error(config.get(level)) {
                errors.push("significance levels must lie strictly between 0 and 1".to_owned());
            }
        }
        let mut identifiers = HashSet::new();
        for (index, claim) in claims.iter().enumerate() {
            let prefix = format!("Claim[{index}]");
            validate_claim(claim, &prefix, &mut errors);
            warnings.extend(unselected_scope(claim, &prefix));
            let id = claim.get("claimId");
            if !identifiers.insert(id.map(Value::to_string)) {
                let id = match id {
                    Some(Value::String(text)) => text.clone(),
                    Some(other) => other.to_string(),
                    None => "undefined".to_owned(),
                };
                errors.push(format!("{prefix}: duplicate claimId {id}"));
            }
        }
        ValidationResult::new(errors, warnings)
    }

    /// Validate a typed configuration.
    pub fn validate(&self, config: &ClaimsEvaluatorConfig) -> ValidationResult {
        Self::validate_json(&json!(config))
    }

    /// Evaluate claims against raw results.
    ///
    /// # Errors
    /// [`EvaluatorError::ClaimsNeedRawResults`] when the context has no raw results, and a statistical error for an invalid level or iteration count.
    pub fn evaluate_typed(
        &self,
        config: &ClaimsEvaluatorConfig,
        input: &EvaluationContext,
        clock: &dyn Clock,
    ) -> Result<EvaluationOutput<ClaimEvaluationSummary>, EvaluatorError> {
        let results = input
            .raw_results
            .as_deref()
            .ok_or(EvaluatorError::ClaimsNeedRawResults)?;

        let mut evaluations = Vec::with_capacity(config.claims.len());
        let mut comparisons = Vec::new();
        let mut slots = Vec::new();
        for (index, claim) in config.claims.iter().enumerate() {
            let evaluation = evaluate_claim(claim, config, results, |setting, correctable| {
                slots.push(Slot {
                    claim: index,
                    setting,
                });
                comparisons.push(correctable);
            })?;
            evaluations.push(evaluation);
        }
        // Fills in the adjusted p-values once every family is complete
        for (slot, (adjusted, significant)) in slots.into_iter().zip(correct_families(&comparisons))
        {
            let evaluation: &mut ClaimEvaluation = &mut evaluations[slot.claim];
            let evidence = match slot.setting {
                Some(setting) => evaluation
                    .settings
                    .as_mut()
                    .and_then(|s| s.get_mut(setting))
                    .map(|s| &mut s.evidence),
                None => evaluation.evidence.as_mut(),
            };
            if let Some(evidence) = evidence {
                evidence.adjusted_p_value = Some(adjusted);
                evidence.significant = Some(significant);
            }
        }

        let data = summary_of(evaluations, clock);
        let metadata = OutputMetadata {
            input_source: input.source(),
            config: Some(json!(config)),
        };
        Ok(EvaluationOutput::new(
            "claims", VERSION, clock, data, metadata,
        ))
    }

    /// Summarise an output.
    pub fn summarize_typed(
        &self,
        output: &EvaluationOutput<ClaimEvaluationSummary>,
    ) -> EvaluationSummary {
        summary_counts(&output.data.summary)
    }

    /// [`Self::evaluate_typed`] with the claims and configuration echoed as `raw` wrote them.
    pub(super) fn evaluate_echoing(
        &self,
        raw: &Value,
        input: &EvaluationContext,
        clock: &dyn Clock,
    ) -> Result<EvaluationOutput<Value>, EvaluatorError> {
        let config: ClaimsEvaluatorConfig = shaped("configuration", raw)?;
        let mut output = self.evaluate_typed(&config, input, clock)?.into_json()?;
        if let Some(evaluations) = output
            .data
            .get_mut("evaluations")
            .and_then(Value::as_array_mut)
        {
            let claims = raw.get("claims").and_then(Value::as_array);
            for (evaluation, claim) in evaluations.iter_mut().zip(claims.into_iter().flatten()) {
                evaluation["claim"] = claim.clone();
            }
        }
        if let Some(metadata) = output.metadata.as_mut() {
            metadata.config = Some(raw.clone());
        }
        Ok(output)
    }
}

fn evaluate_claim(
    claim: &EvaluationClaim,
    config: &ClaimsEvaluatorConfig,
    results: &[EvaluationResult],
    mut correct: impl FnMut(Option<usize>, Correctable),
) -> Result<ClaimEvaluation, EvaluatorError> {
    let mut evaluation = ClaimEvaluation {
        claim: claim.clone(),
        status: ClaimStatus::Pending,
        evidence: None,
        settings: None,
        tallies: None,
        inconclusive_reason: None,
        pending_reason: None,
        notes: None,
    };
    let measured = match claim {
        EvaluationClaim::Documented(documented) => {
            match &documented.documentation {
                Some(documentation) => {
                    evaluation.status = documentation.outcome.into();
                    evaluation.notes = Some(vec![documentation.comparison.clone()]);
                }
                None => {
                    evaluation.pending_reason =
                        Some("No documented comparison with prior work".to_owned());
                }
            }
            return Ok(evaluation);
        }
        EvaluationClaim::Interval(claim) => &claim.measured,
        EvaluationClaim::Point(claim) => &claim.measured,
    };

    let judge = |setting: Option<&ClaimSetting>| -> Result<Judgement, EvaluatorError> {
        let sut = setting
            .and_then(|s| s.sut.as_deref())
            .unwrap_or(&measured.sut);
        let mut selections = vec![&measured.selection];
        selections.extend(setting.map(|s| &s.selection));
        let runs = runs_of(results, sut, &selections);
        Ok(match claim {
            EvaluationClaim::Interval(claim) => {
                let baseline = setting
                    .and_then(|s| s.baseline.as_deref())
                    .or(claim.baseline.as_deref())
                    .map(|id| (id, runs_of(results, id, &selections)));
                judge_interval(claim, config, sut, &runs, baseline)?
            }
            EvaluationClaim::Point(claim) => judge_point(claim, sut, &runs),
            EvaluationClaim::Documented(_) => unreachable!("documented claims return above"),
        })
    };

    let Some(settings) = &measured.settings else {
        let judgement = judge(None)?;
        if let Some(correctable) = judgement.correctable {
            correct(None, correctable);
        }
        evaluation.status = judgement.status;
        evaluation.evidence = Some(judgement.evidence);
        match judgement.status {
            ClaimStatus::Inconclusive => evaluation.inconclusive_reason = judgement.reason,
            ClaimStatus::Pending => evaluation.pending_reason = judgement.reason,
            ClaimStatus::Satisfied | ClaimStatus::Violated => {}
        }
        return Ok(evaluation);
    };

    let mut tallies = StatusTallies::default();
    let mut judged = Vec::with_capacity(settings.len());
    for (index, setting) in settings.iter().enumerate() {
        let judgement = judge(Some(setting))?;
        if let Some(correctable) = judgement.correctable {
            correct(Some(index), correctable);
        }
        *match judgement.status {
            ClaimStatus::Satisfied => &mut tallies.satisfied,
            ClaimStatus::Violated => &mut tallies.violated,
            ClaimStatus::Inconclusive => &mut tallies.inconclusive,
            ClaimStatus::Pending => &mut tallies.pending,
        } += 1;
        judged.push(SettingEvaluation {
            setting_id: setting.setting_id.clone(),
            status: judgement.status,
            evidence: judgement.evidence,
            reason: judgement.reason,
        });
    }

    evaluation.status = if tallies.pending > 0 {
        evaluation.pending_reason = Some("Some settings have no runs".to_owned());
        ClaimStatus::Pending
    } else if tallies.satisfied == judged.len() {
        ClaimStatus::Satisfied
    } else if tallies.violated == judged.len() {
        ClaimStatus::Violated
    } else {
        evaluation.inconclusive_reason = Some("Settings do not agree".to_owned());
        ClaimStatus::Inconclusive
    };
    evaluation.settings = Some(judged);
    evaluation.tallies = Some(tallies);
    Ok(evaluation)
}

fn summary_of(evaluations: Vec<ClaimEvaluation>, clock: &dyn Clock) -> ClaimEvaluationSummary {
    let count = |status| evaluations.iter().filter(|e| e.status == status).count();
    let satisfied = count(ClaimStatus::Satisfied);
    let violated = count(ClaimStatus::Violated);
    let definitive = satisfied + violated;
    let summary = ClaimTotals {
        total: evaluations.len(),
        satisfied,
        violated,
        inconclusive: count(ClaimStatus::Inconclusive),
        pending: count(ClaimStatus::Pending),
        satisfaction_rate: if definitive > 0 {
            satisfied as f64 / definitive as f64
        } else {
            0.0
        },
    };
    ClaimEvaluationSummary {
        version: VERSION.to_owned(),
        timestamp: clock.timestamp(),
        evaluations,
        summary,
    }
}

fn summary_counts(totals: &ClaimTotals) -> EvaluationSummary {
    EvaluationSummary {
        total: totals.total,
        passed: Some(totals.satisfied),
        failed: Some(totals.violated),
        inconclusive: Some(totals.inconclusive),
        pass_rate: Some(totals.satisfaction_rate),
        additional: Some(IndexMap::from([
            ("pending".to_owned(), json!(totals.pending)),
            (
                "satisfactionRate".to_owned(),
                json!(totals.satisfaction_rate),
            ),
        ])),
    }
}

impl Evaluator for ClaimsEvaluator {
    fn evaluation_type(&self) -> &str {
        "claims"
    }

    fn validate_config(&self, config: &Value) -> ValidationResult {
        Self::validate_json(config)
    }

    fn evaluate(
        &self,
        config: &Value,
        input: &Value,
        clock: &dyn Clock,
    ) -> Result<EvaluationOutput<Value>, EvaluatorError> {
        self.evaluate_echoing(config, &shaped("input", input)?, clock)
    }

    fn summarize(
        &self,
        output: &EvaluationOutput<Value>,
    ) -> Result<EvaluationSummary, EvaluatorError> {
        Ok(summary_counts(&field(output, "summary")?))
    }
}
