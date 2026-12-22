"""The inference procedures of claim evaluation.

The algorithms, including the seeded generator that draws the bootstrap resamples, are those of
the TypeScript reference implementation, so that both produce the same numbers from the same data.
The built-in ``sum`` of floats is the compensated summation the specification requires.
"""

from __future__ import annotations

import math
from collections.abc import Callable, Sequence
from dataclasses import dataclass
from statistics import NormalDist
from typing import Literal

DEFAULT_BOOTSTRAP_ITERATIONS = 10_000
DEFAULT_BOOTSTRAP_SEED = 42
DEFAULT_CONFIDENCE_LEVEL = 0.95
WILCOXON_EXACT_LIMIT = 50

_MASK = 0xFFFFFFFF
_NORMAL = NormalDist()


@dataclass(frozen=True)
class ConfidenceInterval:
    lower: float
    upper: float
    level: float


@dataclass(frozen=True)
class WilcoxonResult:
    statistic: float
    p_value: float
    n: int
    method: Literal["exact", "normal"]


def standard_normal_cdf(z: float) -> float:
    """Standard normal CDF, accurate in the far tails."""
    return 0.5 * math.erfc(-z / math.sqrt(2))


def standard_normal_quantile(p: float) -> float:
    """Inverse standard normal CDF; *p* must lie strictly between 0 and 1."""
    return _NORMAL.inv_cdf(p)


def create_random(seed: int) -> Callable[[], int]:
    """xoshiro128** seeded by SplitMix32, returning unsigned 32-bit integers."""
    mixer = seed & _MASK

    def mix() -> int:
        nonlocal mixer
        mixer = (mixer + 0x9E3779B9) & _MASK
        z = mixer
        z = ((z ^ (z >> 16)) * 0x21F0AAAD) & _MASK
        z = ((z ^ (z >> 15)) * 0x735A2D97) & _MASK
        return z ^ (z >> 15)

    s0, s1, s2, s3 = mix(), mix(), mix(), mix()

    def rotate_left(value: int, bits: int) -> int:
        return ((value << bits) | (value >> (32 - bits))) & _MASK

    def next_value() -> int:
        nonlocal s0, s1, s2, s3
        result = (rotate_left((s1 * 5) & _MASK, 7) * 9) & _MASK
        t = (s1 << 9) & _MASK
        s2 ^= s0
        s3 ^= s1
        s1 ^= s2
        s0 ^= s3
        s2 ^= t
        s3 = rotate_left(s3, 11)
        return result

    return next_value


def mean(values: Sequence[float]) -> float:
    return sum(values) / len(values)


def _quantile(ordered: Sequence[float], probability: float) -> float:
    position = probability * (len(ordered) - 1)
    lower = math.floor(position)
    upper = min(lower + 1, len(ordered) - 1)
    return ordered[lower] + (ordered[upper] - ordered[lower]) * (position - lower)


def _resample(values: Sequence[float], next_value: Callable[[], int]) -> list[float]:
    size = len(values)
    return [values[int(next_value() / 0x1_0000_0000 * size)] for _ in range(size)]


def _bias_corrected(statistics: list[float], observed: float, level: float) -> ConfidenceInterval:
    count = len(statistics)
    below = sum(1 for s in statistics if s < observed)
    # Clamped away from 0 and 1 so the quantile stays finite
    proportion = min(max(below / count, 1 / (2 * count)), 1 - 1 / (2 * count))
    bias = standard_normal_quantile(proportion)
    tail = (1 - level) / 2
    ordered = sorted(statistics)

    def at(p: float) -> float:
        return _quantile(ordered, standard_normal_cdf(2 * bias + standard_normal_quantile(p)))

    return ConfidenceInterval(at(tail), at(1 - tail), level)


def bootstrap_mean_interval(
    values: Sequence[float],
    level: float = DEFAULT_CONFIDENCE_LEVEL,
    iterations: int = DEFAULT_BOOTSTRAP_ITERATIONS,
    seed: int = DEFAULT_BOOTSTRAP_SEED,
) -> ConfidenceInterval:
    """Bias-corrected bootstrap interval of the mean. The resamples depend on the value order."""
    if not values:
        raise ValueError("Cannot bootstrap an empty sample")
    if all(v == values[0] for v in values):
        return ConfidenceInterval(values[0], values[0], level)
    next_value = create_random(seed)
    statistics = [mean(_resample(values, next_value)) for _ in range(iterations)]
    return _bias_corrected(statistics, mean(values), level)


def bootstrap_independent_difference_interval(
    first: Sequence[float],
    second: Sequence[float],
    level: float = DEFAULT_CONFIDENCE_LEVEL,
    iterations: int = DEFAULT_BOOTSTRAP_ITERATIONS,
    seed: int = DEFAULT_BOOTSTRAP_SEED,
) -> ConfidenceInterval:
    """Bias-corrected bootstrap interval of mean(first) - mean(second) for independent samples."""
    if not first or not second:
        raise ValueError("Cannot bootstrap an empty sample")
    next_value = create_random(seed)
    statistics: list[float] = []
    for _ in range(iterations):
        a = mean(_resample(first, next_value))
        statistics.append(a - mean(_resample(second, next_value)))
    return _bias_corrected(statistics, mean(first) - mean(second), level)


def _exact_p_value(doubled_ranks: list[int], observed: int) -> float:
    total = sum(doubled_ranks)
    probability = [0.0] * (total + 1)
    probability[0] = 1.0
    for rank in doubled_ranks:
        for s in range(total, -1, -1):
            probability[s] = (probability[s] + (probability[s - rank] if s >= rank else 0)) / 2
    lower = sum(probability[: observed + 1])
    upper = sum(probability[observed:])
    return min(1.0, 2 * min(lower, upper))


def wilcoxon_signed_rank(differences: Sequence[float]) -> WilcoxonResult:
    """Two-sided Wilcoxon signed-rank test on paired differences.

    Zeros are dropped and ties share their mean rank; exact up to ``WILCOXON_EXACT_LIMIT``
    non-zero differences, otherwise a tie-corrected normal approximation.
    """
    ranked = sorted((d for d in differences if d != 0), key=abs)
    n = len(ranked)
    if n == 0:
        return WilcoxonResult(0, 1.0, 0, "exact")

    doubled_ranks: list[int] = []
    tie_term = 0
    start = 0
    while start < n:
        end = start
        while end < n and abs(ranked[end]) == abs(ranked[start]):
            end += 1
        size = end - start
        tie_term += size**3 - size
        doubled_ranks.extend([start + end + 1] * size)
        start = end

    doubled_positive = sum(r for r, d in zip(doubled_ranks, ranked, strict=True) if d > 0)
    positive = doubled_positive / 2
    rank_total = n * (n + 1) / 2
    statistic = min(positive, rank_total - positive)

    if n <= WILCOXON_EXACT_LIMIT:
        return WilcoxonResult(
            statistic, _exact_p_value(doubled_ranks, doubled_positive), n, "exact"
        )

    variance = n * (n + 1) * (2 * n + 1) / 24 - tie_term / 48
    z = (statistic - rank_total / 2) / math.sqrt(variance)
    return WilcoxonResult(statistic, min(1.0, 2 * standard_normal_cdf(z)), n, "normal")


def benjamini_hochberg(
    p_values: Sequence[float], alpha: float = 0.05
) -> tuple[list[float], list[bool]]:
    """Adjusted p-values and rejections for one family, in the order of the input."""
    count = len(p_values)
    order = sorted(range(count), key=lambda i: p_values[i])
    adjusted = [0.0] * count
    running = 1.0
    for rank in range(count, 0, -1):
        index = order[rank - 1]
        running = min(running, p_values[index] * count / rank)
        adjusted[index] = running
    return adjusted, [p <= alpha for p in adjusted]


def cohens_dz(differences: Sequence[float]) -> float | None:
    """Mean paired difference over its standard deviation; None when it is undefined."""
    if len(differences) < 2 or all(d == differences[0] for d in differences):
        return None
    centre = mean(differences)
    variance = sum((d - centre) ** 2 for d in differences) / (len(differences) - 1)
    return centre / math.sqrt(variance)
