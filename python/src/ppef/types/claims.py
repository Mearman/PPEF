"""Evaluation claims type definitions.

A claim is a testable assertion registered before the runs that adjudicate it. Its ``kind``
chooses the rule that decides it: ``interval`` (default), ``point`` or ``documented``.
"""

from __future__ import annotations

from typing import Literal

from pydantic import BaseModel, ConfigDict, Field

from .case import Primitive

type ValidityScope = Literal["global", "caseClass", "parameterRange", "localStructure"]
type ComparisonDirection = Literal["greater", "less"]
type ClaimStatus = Literal["satisfied", "violated", "inconclusive", "pending"]


class _Strict(BaseModel):
    """Unknown fields are rejected, so a misspelt one cannot silently change an outcome."""

    model_config = ConfigDict(populate_by_name=True, extra="forbid")


class _Selection(_Strict):
    scope_constraints: dict[str, Primitive | list[Primitive]] | None = Field(
        default=None, alias="scopeConstraints"
    )
    parameter_ranges: dict[str, tuple[float, float]] | None = Field(
        default=None, alias="parameterRanges"
    )


class ClaimSetting(_Selection):
    setting_id: str = Field(alias="settingId")
    sut: str | None = None
    baseline: str | None = None


class _Measured(_Selection):
    claim_id: str = Field(alias="claimId")
    description: str
    scope: ValidityScope
    tags: list[str] | None = None
    citation: str | None = None
    sut: str
    metric: str
    direction: ComparisonDirection
    settings: list[ClaimSetting] | None = Field(default=None, min_length=1)


class IntervalClaim(_Measured):
    """A comparison with ``baseline``, or an absolute claim without one."""

    kind: Literal["interval"] | None = None
    baseline: str | None = None
    threshold: float | None = None
    significance_level: float | None = Field(default=None, alias="significanceLevel", gt=0, lt=1)
    secondary_significance_level: float | None = Field(
        default=None, alias="secondarySignificanceLevel", gt=0, lt=1
    )
    family: str | None = None
    pairing: Literal["paired", "independent"] | None = None
    pairing_rationale: str | None = Field(default=None, alias="pairingRationale")


class PointClaim(_Measured):
    """The measured mean against a fixed reference value."""

    kind: Literal["point"]
    threshold: float


class Documentation(_Strict):
    outcome: Literal["satisfied", "violated", "inconclusive"]
    comparison: str
    citations: list[str] = Field(min_length=1)


class DocumentedClaim(_Strict):
    """A claim adjudicated by documentation; pending without it."""

    claim_id: str = Field(alias="claimId")
    description: str
    scope: ValidityScope
    tags: list[str] | None = None
    citation: str | None = None
    kind: Literal["documented"]
    documentation: Documentation | None = None


type EvaluationClaim = IntervalClaim | PointClaim | DocumentedClaim


class IntervalOutput(BaseModel):
    lower: float
    upper: float
    level: float


class SecondaryOutcome(BaseModel):
    interval: IntervalOutput
    status: ClaimStatus


class ClaimEvidence(BaseModel):
    model_config = ConfigDict(populate_by_name=True)

    n: int
    excluded_cases: int | None = Field(default=None, alias="excludedCases")
    primary_value: float | None = Field(default=None, alias="primaryValue")
    baseline_value: float | None = Field(default=None, alias="baselineValue")
    delta: float | None = None
    ratio: float | None = None
    interval: IntervalOutput | None = None
    secondary: SecondaryOutcome | None = None
    test: Literal["wilcoxon-signed-rank", "mann-whitney-u"] | None = None
    p_value: float | None = Field(default=None, alias="pValue")
    adjusted_p_value: float | None = Field(default=None, alias="adjustedPValue")
    significant: bool | None = None
    effect_size: float | None = Field(default=None, alias="effectSize")


class SettingEvaluation(BaseModel):
    model_config = ConfigDict(populate_by_name=True)

    setting_id: str = Field(alias="settingId")
    status: ClaimStatus
    evidence: ClaimEvidence
    reason: str | None = None


class ClaimEvaluation(BaseModel):
    model_config = ConfigDict(populate_by_name=True)

    claim: EvaluationClaim
    status: ClaimStatus
    evidence: ClaimEvidence | None = None
    settings: list[SettingEvaluation] | None = None
    tallies: dict[ClaimStatus, int] | None = None
    inconclusive_reason: str | None = Field(default=None, alias="inconclusiveReason")
    pending_reason: str | None = Field(default=None, alias="pendingReason")
    notes: list[str] | None = None


class ClaimEvaluationSummary(BaseModel):
    model_config = ConfigDict(populate_by_name=True)

    version: str
    timestamp: str
    evaluations: list[ClaimEvaluation]
    summary: dict[str, object]
