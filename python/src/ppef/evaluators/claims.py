"""Claims Evaluator.

Decides registered claims from raw results: a claim whose runs have not been made is pending;
an interval claim is satisfied or violated when the bias-corrected bootstrap interval lies wholly
beyond the threshold on one side, and inconclusive when it overlaps it or there are too few
observations. The significance test, its correction and the effect size are reported beside the
outcome and never decide it.
"""

from __future__ import annotations

from collections.abc import Callable
from datetime import UTC, datetime
from typing import Any

from ppef.statistical.inference import (
    DEFAULT_BOOTSTRAP_ITERATIONS,
    DEFAULT_BOOTSTRAP_SEED,
    ConfidenceInterval,
    bootstrap_mean_interval,
    mean,
)
from ppef.types.claims import (
    ClaimEvaluation,
    ClaimEvidence,
    ClaimSetting,
    ClaimStatus,
    ComparisonDirection,
    DocumentedClaim,
    EvaluationClaim,
    IntervalClaim,
    IntervalOutput,
    PointClaim,
    SecondaryOutcome,
    SettingEvaluation,
)
from ppef.types.evaluator import (
    ClaimsEvaluatorConfig,
    EvaluationSummary,
    EvaluationType,
    ValidationResult,
)

from .comparison import Correctable, compare_observations, correct_families
from .observations import in_case_order, in_scope, values_by_case

MINIMUM_OBSERVATIONS = 5
DEFAULT_SIGNIFICANCE = 0.05

type RunsOf = Callable[[str], list[dict[str, Any]]]
type Judgement = tuple[ClaimStatus, ClaimEvidence, str | None]


def _interval_status(
    interval: ConfidenceInterval, threshold: float, direction: ComparisonDirection
) -> ClaimStatus:
    above = interval.lower > threshold
    below = interval.upper < threshold
    if not above and not below:
        return "inconclusive"
    return "satisfied" if above == (direction == "greater") else "violated"


def _output(interval: ConfidenceInterval) -> IntervalOutput:
    return IntervalOutput(lower=interval.lower, upper=interval.upper, level=interval.level)


def _case_count(runs: list[dict[str, Any]]) -> int:
    return len({r["run"]["caseId"] for r in runs})


def _excluded(count: int) -> int | None:
    """Cases with runs but no observation; None, and so omitted, when there are none."""
    return count if count > 0 else None


class ClaimsEvaluator:
    """Claims evaluator -- evaluates registered claims against raw results."""

    VERSION = "2.0.0"

    @property
    def type(self) -> EvaluationType:
        return "claims"

    def validate_config(self, config: ClaimsEvaluatorConfig) -> ValidationResult:
        """Validate claims evaluator configuration."""
        errors: list[str] = []
        warnings: list[str] = []

        if not config.claims:
            warnings.append("No claims provided - evaluation will produce empty results")

        identifiers: set[str] = set()
        for i, claim in enumerate(config.claims):
            if (
                isinstance(claim, IntervalClaim)
                and claim.pairing == "independent"
                and not claim.pairing_rationale
            ):
                errors.append(f"Claim[{i}]: independent samples need a pairingRationale")
            if claim.claim_id in identifiers:
                errors.append(f"Claim[{i}]: duplicate claimId {claim.claim_id}")
            identifiers.add(claim.claim_id)
            if isinstance(claim, DocumentedClaim):
                continue
            setting_ids = [s.setting_id for s in claim.settings or []]
            if len(set(setting_ids)) < len(setting_ids):
                errors.append(f"Claim[{i}]: settingId values must be distinct")
            selects = any(
                s.scope_constraints or s.parameter_ranges for s in [claim, *(claim.settings or [])]
            )
            if claim.scope != "global" and not selects:
                warnings.append(
                    f"Claim[{i}]: scope is {claim.scope} but no scopeConstraints or"
                    " parameterRanges select runs, so it is decided on all cases"
                )

        return ValidationResult(valid=not errors, errors=errors or None, warnings=warnings or None)

    def evaluate(
        self,
        config: ClaimsEvaluatorConfig,
        input_data: dict[str, Any],
    ) -> dict[str, Any]:
        """Evaluate claims; ``input_data["rawResults"]`` is required."""
        results: list[dict[str, Any]] | None = input_data.get("rawResults")
        if results is None:
            raise ValueError(
                "Claims are decided from paired observations: provide rawResults"
                " (a results file, not an aggregates file)"
            )

        comparisons: list[Correctable] = []
        evaluations = [
            self._evaluate_claim(claim, config, results, comparisons) for claim in config.claims
        ]
        # Fills in the adjusted p-values once every family is complete
        correct_families(comparisons)

        return {
            "type": "claims",
            "version": self.VERSION,
            "timestamp": datetime.now(UTC).isoformat(),
            "data": self._create_claim_summary(evaluations),
            "metadata": {
                "inputSource": input_data.get("metadata", {}).get("source"),
                "config": config.model_dump(by_alias=True, exclude_none=True),
            },
        }

    def summarize(self, output: dict[str, Any]) -> dict[str, Any]:
        """Summarize evaluation output."""
        summary = output["data"]["summary"]
        return EvaluationSummary(
            total=summary["total"],
            passed=summary["satisfied"],
            failed=summary["violated"],
            inconclusive=summary["inconclusive"],
            passRate=summary["satisfactionRate"],
            additional={
                "pending": summary["pending"],
                "satisfactionRate": summary["satisfactionRate"],
            },
        ).model_dump(by_alias=True)

    def _evaluate_claim(
        self,
        claim: EvaluationClaim,
        config: ClaimsEvaluatorConfig,
        results: list[dict[str, Any]],
        comparisons: list[Correctable],
    ) -> ClaimEvaluation:
        if isinstance(claim, DocumentedClaim):
            if claim.documentation is None:
                return ClaimEvaluation(
                    claim=claim,
                    status="pending",
                    pendingReason="No documented comparison with prior work",
                )
            return ClaimEvaluation(
                claim=claim,
                status=claim.documentation.outcome,
                notes=[claim.documentation.comparison],
            )

        def judge(setting: ClaimSetting | None) -> Judgement:
            constraints = dict(claim.scope_constraints or {})
            ranges = dict(claim.parameter_ranges or {})
            sut = claim.sut
            if setting is not None:
                constraints.update(setting.scope_constraints or {})
                ranges.update(setting.parameter_ranges or {})
                sut = setting.sut or sut

            def runs_of(sut_id: str) -> list[dict[str, Any]]:
                return [
                    r
                    for r in results
                    if r["run"]["sut"] == sut_id and in_scope(r, constraints, ranges)
                ]

            if isinstance(claim, PointClaim):
                return self._judge_point(claim, sut, runs_of)
            baseline = (setting.baseline if setting else None) or claim.baseline
            return self._judge_interval(claim, config, sut, baseline, runs_of, comparisons)

        if claim.settings is None:
            status, evidence, reason = judge(None)
            return ClaimEvaluation(
                claim=claim,
                status=status,
                evidence=evidence,
                inconclusiveReason=reason if status == "inconclusive" else None,
                pendingReason=reason if status == "pending" else None,
            )

        settings: list[SettingEvaluation] = []
        for setting in claim.settings:
            setting_status, evidence, reason = judge(setting)
            settings.append(
                SettingEvaluation(
                    settingId=setting.setting_id,
                    status=setting_status,
                    evidence=evidence,
                    reason=reason,
                )
            )
        tallies: dict[ClaimStatus, int] = {
            "satisfied": 0,
            "violated": 0,
            "inconclusive": 0,
            "pending": 0,
        }
        for evaluated in settings:
            tallies[evaluated.status] += 1

        status: ClaimStatus = "inconclusive"
        if tallies["pending"]:
            status = "pending"
        elif tallies["satisfied"] == len(settings):
            status = "satisfied"
        elif tallies["violated"] == len(settings):
            status = "violated"

        result = ClaimEvaluation(
            claim=claim,
            status=status,
            tallies=tallies,
            inconclusiveReason="Settings do not agree" if status == "inconclusive" else None,
            pendingReason="Some settings have no runs" if status == "pending" else None,
        )
        # Assigned, not passed in, so the settings' evidence objects stay shared with the
        # correction, which fills in their adjusted p-values afterwards
        result.settings = settings
        return result

    def _judge_point(self, claim: PointClaim, sut: str, runs_of: RunsOf) -> Judgement:
        runs = runs_of(sut)
        if not runs:
            return "pending", ClaimEvidence(n=0), f"No runs of {sut} in scope"
        values = in_case_order(values_by_case(runs, claim.metric))
        left = _excluded(_case_count(runs) - len(values))
        if not values:
            reason = f"No run of {sut} has a value of {claim.metric}"
            return "inconclusive", ClaimEvidence(n=0, excludedCases=left), reason
        measured = mean(values)
        beyond = (
            measured > claim.threshold
            if claim.direction == "greater"
            else measured < claim.threshold
        )
        status: ClaimStatus = "satisfied" if beyond else "violated"
        evidence = ClaimEvidence(n=len(values), primaryValue=measured, excludedCases=left)
        return status, evidence, None

    def _judge_interval(
        self,
        claim: IntervalClaim,
        config: ClaimsEvaluatorConfig,
        sut: str,
        baseline: str | None,
        runs_of: RunsOf,
        comparisons: list[Correctable],
    ) -> Judgement:
        runs = runs_of(sut)
        baseline_runs = None if baseline is None else runs_of(baseline)
        missing = [] if runs else [sut]
        if baseline is not None and not baseline_runs:
            missing.append(baseline)
        if missing:
            reason = f"No runs of {' or '.join(missing)} in scope"
            return "pending", ClaimEvidence(n=0), reason

        alpha = claim.significance_level or config.significance_level or DEFAULT_SIGNIFICANCE
        secondary_alpha = claim.secondary_significance_level or config.secondary_significance_level
        minimum = config.min_observations or MINIMUM_OBSERVATIONS
        iterations = config.iterations or DEFAULT_BOOTSTRAP_ITERATIONS
        seed = DEFAULT_BOOTSTRAP_SEED if config.seed is None else config.seed
        threshold = claim.threshold or 0.0
        primary_values = values_by_case(runs, claim.metric)
        baseline_values = (
            None if baseline_runs is None else values_by_case(baseline_runs, claim.metric)
        )

        def infer_at(level: float) -> tuple[ClaimEvidence, ConfidenceInterval | None]:
            if baseline_values is None:
                values = in_case_order(primary_values)
                if not values:
                    return ClaimEvidence(n=0), None
                interval = bootstrap_mean_interval(values, level, iterations, seed)
                evidence = ClaimEvidence(
                    n=len(values), primaryValue=mean(values), interval=_output(interval)
                )
                return evidence, interval
            comparison = compare_observations(
                primary_values,
                baseline_values,
                claim.pairing or "paired",
                level,
                iterations,
                seed,
            )
            a, b = comparison.primary_value, comparison.baseline_value
            evidence = ClaimEvidence(
                n=comparison.n,
                primaryValue=a,
                baselineValue=b,
                delta=None if a is None or b is None else a - b,
                ratio=None if a is None or b is None or b == 0 else a / b,
                interval=None if comparison.interval is None else _output(comparison.interval),
                test=comparison.test,
                pValue=comparison.p_value,
                effectSize=comparison.effect_size,
            )
            return evidence, comparison.interval

        evidence, interval = infer_at(1 - alpha)
        # Independent samples share no cases, so each side is counted on its own
        if claim.pairing == "independent" and baseline_runs and baseline_values is not None:
            cases = _case_count(runs) + _case_count(baseline_runs)
            used = len(primary_values) + len(baseline_values)
        else:
            cases = _case_count([*runs, *(baseline_runs or [])])
            used = evidence.n
        evidence.excluded_cases = _excluded(cases - used)
        enough = evidence.n >= minimum

        def status_at(candidate: ConfidenceInterval | None) -> ClaimStatus:
            if not enough or candidate is None:
                return "inconclusive"
            return _interval_status(candidate, threshold, claim.direction)

        if secondary_alpha is not None and interval is not None:
            _, secondary = infer_at(1 - secondary_alpha)
            if secondary is not None:
                evidence.secondary = SecondaryOutcome(
                    interval=_output(secondary), status=status_at(secondary)
                )

        # Too few observations to decide also keeps a comparison out of its correction family
        if enough and interval is not None and evidence.p_value is not None:

            def apply(adjusted: float, significant: bool) -> None:
                evidence.adjusted_p_value = adjusted
                evidence.significant = significant

            comparisons.append(
                Correctable(claim.family or claim.metric, alpha, evidence.p_value, interval, apply)
            )

        status = status_at(interval)
        reason = None
        if not enough:
            reason = f"{evidence.n} observations, fewer than {minimum}"
        elif status == "inconclusive":
            reason = "The confidence interval overlaps the threshold"
        return status, evidence, reason

    def _create_claim_summary(self, evaluations: list[ClaimEvaluation]) -> dict[str, Any]:
        def count(status: ClaimStatus) -> int:
            return sum(1 for e in evaluations if e.status == status)

        satisfied, violated = count("satisfied"), count("violated")
        definitive = satisfied + violated

        return {
            "version": self.VERSION,
            "timestamp": datetime.now(UTC).isoformat(),
            "evaluations": [e.model_dump(by_alias=True, exclude_none=True) for e in evaluations],
            "summary": {
                "total": len(evaluations),
                "satisfied": satisfied,
                "violated": violated,
                "inconclusive": count("inconclusive"),
                "pending": count("pending"),
                "satisfactionRate": satisfied / definitive if definitive > 0 else 0.0,
            },
        }
