"""Validate an evaluator configuration and run the evaluator on results.

Shared by the ``evaluate`` command and the evaluators declared in an experiment configuration.
"""

from __future__ import annotations

from collections.abc import Callable
from dataclasses import dataclass
from typing import Any

from ppef.types.aggregate import AggregatedResult
from ppef.types.evaluator import (
    ClaimsEvaluatorConfig,
    ExploratoryEvaluatorConfig,
    MetricsEvaluatorConfig,
    RobustnessEvaluatorConfig,
)

_CONFIG_TYPES: dict[str, type[Any]] = {
    "claims": ClaimsEvaluatorConfig,
    "robustness": RobustnessEvaluatorConfig,
    "metrics": MetricsEvaluatorConfig,
    "exploratory": ExploratoryEvaluatorConfig,
}


@dataclass
class PreparedEvaluator:
    """A configuration that passed validation, ready to run."""

    warnings: list[str]
    run: Callable[
        [list[dict[str, Any]], list[dict[str, Any]] | None, str],
        tuple[dict[str, Any], dict[str, Any]],
    ]


def prepare_evaluator(evaluation_type: str, raw_config: dict[str, Any]) -> PreparedEvaluator:
    """Validate a configuration before anything runs.

    Raises:
        ValueError: the type is unsupported or the configuration is invalid.
    """
    from ppef.evaluators.registry import EvaluatorRegistry

    model = _CONFIG_TYPES.get(evaluation_type)
    evaluator: Any = EvaluatorRegistry.get(evaluation_type)  # type: ignore[arg-type]
    if model is None or evaluator is None:
        raise ValueError(f"Unsupported evaluator type: {evaluation_type}")

    config = model.model_validate(raw_config)
    validation = evaluator.validate_config(config)
    if not validation.valid:
        messages: list[str] = validation.errors or []
        errors = "\n".join(f"  - {e}" for e in messages)
        raise ValueError(f"Evaluator configuration validation failed:\n{errors}")

    def run(
        aggregates: list[dict[str, Any]],
        raw_results: list[dict[str, Any]] | None,
        source: str,
    ) -> tuple[dict[str, Any], dict[str, Any]]:
        if evaluation_type == "robustness":
            if not raw_results:
                raise ValueError("Robustness evaluation requires raw results, but none found")
            output = evaluator.evaluate(config, raw_results)
        else:
            output = evaluator.evaluate(
                config,
                {
                    "aggregates": [AggregatedResult.model_validate(a) for a in aggregates],
                    "rawResults": raw_results,
                    "metadata": {"source": source},
                },
            )
        return output, evaluator.summarize(output)

    return PreparedEvaluator(warnings=validation.warnings or [], run=run)
