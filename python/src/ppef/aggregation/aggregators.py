"""Aggregation functions.

Pure functions for computing aggregated statistics from evaluation results.
"""

from __future__ import annotations

import math
from dataclasses import dataclass
from typing import Any

from ppef.evaluators.observations import in_case_order, values_by_case
from ppef.statistical.inference import (
    bootstrap_mean_interval,
    cohens_dz,
    wilcoxon_signed_rank,
)


@dataclass
class SummaryStatsResult:
    """Summary statistics for a numeric array."""

    n: int
    mean: float
    median: float
    min: float
    max: float
    std: float | None = None
    confidence95: tuple[float, float] | None = None
    sum: float | None = None
    p25: float | None = None
    p75: float | None = None


def compute_summary_stats(values: list[float]) -> SummaryStatsResult:
    """Compute summary statistics for an array of numbers."""
    if len(values) == 0:
        return SummaryStatsResult(
            n=0,
            mean=float("nan"),
            median=float("nan"),
            min=float("nan"),
            max=float("nan"),
        )

    n = len(values)
    sorted_values = sorted(values)
    total = sum(values)
    mean = total / n
    min_val = sorted_values[0]
    max_val = sorted_values[n - 1]

    # Median
    mid_index = n // 2
    if n % 2 == 0:
        median = (sorted_values[mid_index - 1] + sorted_values[mid_index]) / 2
    else:
        median = sorted_values[mid_index]

    # Standard deviation (sample)
    std: float | None = None
    if n > 1:
        squared_diffs = [(v - mean) ** 2 for v in values]
        variance = sum(squared_diffs) / (n - 1)
        std = math.sqrt(variance)

    # Bootstrap interval, which assumes no distribution; sorted so input order does not matter
    confidence95: tuple[float, float] | None = None
    if n > 1:
        interval = bootstrap_mean_interval(sorted_values)
        confidence95 = (interval.lower, interval.upper)

    # Percentiles
    p25 = sorted_values[math.floor(n * 0.25)]
    p75 = sorted_values[math.floor(n * 0.75)]

    return SummaryStatsResult(
        n=n,
        mean=mean,
        median=median,
        min=min_val,
        max=max_val,
        std=std,
        confidence95=confidence95,
        sum=total,
        p25=p25,
        p75=p75,
    )


def compute_speedup(baseline_time: float, treatment_time: float) -> float:
    """Compute speedup ratio (baseline / treatment)."""
    if treatment_time == 0:
        return float("inf")
    return baseline_time / treatment_time


def compute_max_speedup(pairs: list[tuple[float, float]]) -> float:
    """Compute maximum speedup from multiple pairs."""
    if len(pairs) == 0:
        return 0
    return max(compute_speedup(b, t) for b, t in pairs)


def compute_comparison(
    primary_results: list[dict[str, Any]],
    baseline_results: list[dict[str, Any]],
    metric_name: str,
) -> dict[str, Any]:
    """Compute comparison metrics between primary and baseline results.

    Results are dicts with at minimum: run.caseId and metrics.numeric[metric_name]
    """
    # One observation per case, matched between the two SUTs
    primary_by_case = values_by_case(primary_results, metric_name)
    baseline_by_case = values_by_case(baseline_results, metric_name)
    shared = [case_id for case_id in primary_by_case if case_id in baseline_by_case]

    if not shared:
        return {"deltas": {"default": 0}, "ratios": {"default": 1}}

    primary_values = in_case_order(primary_by_case, shared)
    baseline_values = in_case_order(baseline_by_case, shared)
    differences = [a - b for a, b in zip(primary_values, baseline_values, strict=True)]

    primary_mean = sum(primary_values) / len(primary_values)
    baseline_mean = sum(baseline_values) / len(baseline_values)
    test = wilcoxon_signed_rank(differences)

    return {
        "deltas": {"default": primary_mean - baseline_mean},
        "ratios": {"default": float("inf") if baseline_mean == 0 else primary_mean / baseline_mean},
        "betterRate": sum(1 for d in differences if d > 0) / len(differences),
        "testedMetric": metric_name,
        "wStatistic": test.statistic,
        "pValue": test.p_value,
        "effectSize": cohens_dz(differences),
    }


def aggregate_by_sut(
    results: list[dict[str, Any]], compute_comparisons: bool = False
) -> list[dict[str, Any]]:
    """Aggregate raw results by SUT, optionally comparing each primary SUT with the baselines."""
    by_sut: dict[str, list[dict[str, Any]]] = {}
    for r in results:
        by_sut.setdefault(r.get("run", {}).get("sut", "unknown"), []).append(r)

    aggregates: list[dict[str, Any]] = []
    for sut_id, sut_results in by_sut.items():
        metric_names: set[str] = set()
        for r in sut_results:
            metric_names.update(r.get("metrics", {}).get("numeric", {}).keys())

        metrics_summary: dict[str, dict[str, Any]] = {}
        for metric_name in sorted(metric_names):
            values = [
                r["metrics"]["numeric"][metric_name]
                for r in sut_results
                if metric_name in r.get("metrics", {}).get("numeric", {})
            ]
            if values:
                stats = compute_summary_stats(values)
                metrics_summary[metric_name] = {
                    "n": stats.n,
                    "mean": stats.mean,
                    "median": stats.median,
                    "min": stats.min,
                    "max": stats.max,
                    "std": stats.std,
                    "confidence95": list(stats.confidence95) if stats.confidence95 else None,
                    "p25": stats.p25,
                    "p75": stats.p75,
                }

        sut_role = sut_results[0].get("run", {}).get("sutRole", "primary")
        entry: dict[str, Any] = {
            "sut": sut_id,
            "sutRole": sut_role,
            "group": {
                "runCount": len(sut_results),
                "caseCount": len({r.get("run", {}).get("caseId", "") for r in sut_results}),
            },
            "correctness": {},
            "metrics": metrics_summary,
        }

        if compute_comparisons and sut_role == "primary" and metric_names:
            tested = min(metric_names)
            comparisons = {
                other: compute_comparison(sut_results, other_results, tested)
                for other, other_results in by_sut.items()
                if other_results[0].get("run", {}).get("sutRole", "primary") == "baseline"
            }
            if comparisons:
                entry["comparisons"] = comparisons

        aggregates.append(entry)
    return aggregates


def compute_rankings(
    results: list[dict[str, Any]],
    metric_name: str,
    ascending: bool = False,
) -> list[dict[str, Any]]:
    """Compute rankings from results."""
    with_values: list[dict[str, Any]] = []
    for result in results:
        metrics_r: dict[str, Any] = result.get("metrics", {})
        numeric_r: dict[str, Any] = metrics_r.get("numeric", {})
        value: float | None = numeric_r.get(metric_name)
        if value is not None and not math.isnan(value):
            with_values.append({"result": result, "value": value})

    with_values.sort(key=lambda x: float(x["value"]), reverse=not ascending)

    return [{**item, "rank": index + 1} for index, item in enumerate(with_values)]
