"""One value per SUT and case: the unit every claim and comparison is computed on."""

from __future__ import annotations

import math
from collections.abc import Iterable
from typing import Any, cast

from ppef.statistical.inference import mean


def metric_value(result: dict[str, Any], metric: str) -> float | None:
    """A finite metric value from the top-level metrics, then ``metrics.numeric``."""
    metrics: dict[str, Any] = result.get("metrics", {})
    value: Any = metrics.get(metric)
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        value = metrics.get("numeric", {}).get(metric)
    if value is None or not math.isfinite(value):
        return None
    return float(value)


def in_scope(
    result: dict[str, Any],
    constraints: dict[str, Any],
    ranges: dict[str, tuple[float, float]],
) -> bool:
    """``caseClass`` matches the run's case class; every other key matches its configuration."""
    run: dict[str, Any] = result["run"]
    config: dict[str, Any] = run.get("config") or {}
    for key, allowed in constraints.items():
        source = run if key == "caseClass" else config
        options = cast("list[Any]", allowed if isinstance(allowed, list) else [allowed])
        # bool is an int in Python; a flag must not match the number 1
        if key not in source or not any(
            source[key] == option and isinstance(source[key], bool) == isinstance(option, bool)
            for option in options
        ):
            return False
    for key, (minimum, maximum) in ranges.items():
        actual = config.get(key)
        if (
            isinstance(actual, bool)
            or not isinstance(actual, (int, float))
            or not minimum <= actual <= maximum
        ):
            return False
    return True


def values_by_case(runs: Iterable[dict[str, Any]], metric: str) -> dict[str, float]:
    """Mean of the metric per case; repetitions of a case are one observation."""
    collected: dict[str, list[float]] = {}
    for result in runs:
        value = metric_value(result, metric)
        if value is not None:
            collected.setdefault(result["run"]["caseId"], []).append(value)
    return {case_id: mean(sorted(values)) for case_id, values in collected.items()}


def in_case_order(values: dict[str, float], case_ids: Iterable[str] | None = None) -> list[float]:
    """Values ordered by case ID, so resampling does not depend on the order of the runs."""
    return [values[c] for c in sorted(values if case_ids is None else case_ids)]
