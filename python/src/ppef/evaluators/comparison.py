"""The inference of one comparison, shared by the claims and exploratory evaluators."""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass
from typing import Literal

from ppef.statistical.inference import (
    ConfidenceInterval,
    benjamini_hochberg,
    bootstrap_independent_difference_interval,
    bootstrap_mean_interval,
    cohens_dz,
    mean,
    wilcoxon_signed_rank,
)
from ppef.statistical.mann_whitney import cohens_d, mann_whitney_u_test

from .observations import in_case_order


@dataclass
class Comparison:
    n: int
    test: Literal["wilcoxon-signed-rank", "mann-whitney-u"]
    primary_value: float | None = None
    baseline_value: float | None = None
    interval: ConfidenceInterval | None = None
    p_value: float | None = None
    effect_size: float | None = None


def compare_observations(
    primary: dict[str, float],
    baseline: dict[str, float],
    pairing: Literal["paired", "independent"],
    level: float,
    iterations: int,
    seed: int,
) -> Comparison:
    """Compare two SUTs' per-case values; ``paired`` uses the cases both ran."""
    if pairing == "independent":
        a, b = in_case_order(primary), in_case_order(baseline)
        n = min(len(a), len(b))
        if n == 0:
            return Comparison(n, "mann-whitney-u")
        sign = (mean(a) > mean(b)) - (mean(a) < mean(b))
        return Comparison(
            n,
            "mann-whitney-u",
            mean(a),
            mean(b),
            bootstrap_independent_difference_interval(a, b, level, iterations, seed),
            mann_whitney_u_test(a, b).p_value,
            # With no variation in either sample the standardised difference is undefined
            cohens_d(a, b) * sign if n > 1 and len(set(a)) + len(set(b)) > 2 else None,
        )

    shared = [case_id for case_id in primary if case_id in baseline]
    if not shared:
        return Comparison(0, "wilcoxon-signed-rank")
    a, b = in_case_order(primary, shared), in_case_order(baseline, shared)
    differences = [x - y for x, y in zip(a, b, strict=True)]
    return Comparison(
        len(shared),
        "wilcoxon-signed-rank",
        mean(a),
        mean(b),
        bootstrap_mean_interval(differences, level, iterations, seed),
        wilcoxon_signed_rank(differences).p_value,
        cohens_dz(differences),
    )


@dataclass
class Correctable:
    family: str
    alpha: float
    p_value: float
    interval: ConfidenceInterval
    apply: Callable[[float, bool], None]


def correct_families(comparisons: list[Correctable]) -> None:
    """Benjamini-Hochberg within each family; significant also needs an interval excluding zero."""
    families: dict[str, list[Correctable]] = {}
    for comparison in comparisons:
        families.setdefault(comparison.family, []).append(comparison)
    for members in families.values():
        adjusted, _ = benjamini_hochberg([m.p_value for m in members])
        for member, p_value in zip(members, adjusted, strict=True):
            excludes_zero = member.interval.lower > 0 or member.interval.upper < 0
            member.apply(p_value, p_value <= member.alpha and excludes_zero)
