"""Conformance tests for the inference procedures (spec/conformance/inference-vectors.json)."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

import pytest

from ppef.statistical.inference import (
    benjamini_hochberg,
    bootstrap_independent_difference_interval,
    bootstrap_mean_interval,
    create_random,
    standard_normal_cdf,
    wilcoxon_signed_rank,
)

SPEC_DIR = Path(__file__).resolve().parent.parent.parent.parent / "spec" / "conformance"
VECTORS: dict[str, Any] = json.loads((SPEC_DIR / "inference-vectors.json").read_text())


def close(expected: float) -> Any:
    return pytest.approx(expected, rel=VECTORS["tolerance"], abs=1e-30)


def test_generator_stream() -> None:
    next_value = create_random(42)
    assert [next_value() for _ in VECTORS["rng42"]] == VECTORS["rng42"]


@pytest.mark.parametrize("name", list(VECTORS["ci"]))
@pytest.mark.parametrize("level", ["95", "99"])
def test_bias_corrected_interval(name: str, level: str) -> None:
    vector = VECTORS["ci"][name]
    interval = bootstrap_mean_interval(vector["values"], int(level) / 100)
    assert (interval.lower, interval.upper) == (close(vector[level][0]), close(vector[level][1]))


def test_independent_difference_interval() -> None:
    vector = VECTORS["independent"]
    interval = bootstrap_independent_difference_interval(vector["first"], vector["second"])
    assert (interval.lower, interval.upper) == (close(vector["95"][0]), close(vector["95"][1]))


@pytest.mark.parametrize("name", list(VECTORS["wilcoxon"]))
def test_wilcoxon(name: str) -> None:
    vector = VECTORS["wilcoxon"][name]
    result = wilcoxon_signed_rank(vector["differences"])
    assert result.statistic == vector["statistic"]
    assert result.p_value == close(vector["pValue"])


def test_benjamini_hochberg() -> None:
    adjusted, _ = benjamini_hochberg(VECTORS["bh"]["pValues"])
    assert adjusted == [close(p) for p in VECTORS["bh"]["adjusted"]]


@pytest.mark.parametrize("z", list(VECTORS["normal"]))
def test_normal_cdf(z: str) -> None:
    assert standard_normal_cdf(float(z)) == close(VECTORS["normal"][z])
