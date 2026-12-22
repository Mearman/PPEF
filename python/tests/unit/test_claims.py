"""The claims evaluator's outcome rules."""

from __future__ import annotations

from typing import Any

from ppef.evaluators.claims import ClaimsEvaluator
from ppef.types.evaluator import ClaimsEvaluatorConfig


def runs(sut: str, values: list[float]) -> list[dict[str, Any]]:
    return [
        {
            "run": {"sut": sut, "caseId": f"case-{i}"},
            "metrics": {"numeric": {"score": value}},
        }
        for i, value in enumerate(values)
    ]


def claim(**overrides: Any) -> dict[str, Any]:
    return {
        "claimId": "C1",
        "description": "a beats b",
        "sut": "a",
        "baseline": "b",
        "metric": "score",
        "direction": "greater",
        "scope": "global",
        **overrides,
    }


def decide(claims: list[dict[str, Any]], results: list[dict[str, Any]]) -> list[dict[str, Any]]:
    config = ClaimsEvaluatorConfig.model_validate({"claims": claims})
    output = ClaimsEvaluator().evaluate(config, {"rawResults": results})
    return output["data"]["evaluations"]


HIGH = [10, 11, 12, 13, 14, 15]
LOW = [1, 3, 2, 5, 4, 6]
RESULTS = runs("a", HIGH) + runs("b", LOW)


def test_satisfied_and_violated() -> None:
    [satisfied] = decide([claim()], RESULTS)
    assert satisfied["status"] == "satisfied"
    assert satisfied["evidence"]["pValue"] == 0.03125
    assert satisfied["evidence"]["adjustedPValue"] == 0.03125
    assert satisfied["evidence"]["significant"] is True
    assert decide([claim(direction="less")], RESULTS)[0]["status"] == "violated"


def test_inconclusive_below_five_pairs_and_pending_without_runs() -> None:
    assert decide([claim()], runs("a", HIGH[:4]) + runs("b", LOW))[0]["status"] == "inconclusive"
    assert decide([claim()], runs("a", HIGH))[0]["status"] == "pending"


def test_settings_tally_and_correct() -> None:
    settings = [{"settingId": "against-b", "baseline": "b"}, {"settingId": "self", "baseline": "a"}]
    [outcome] = decide([claim(settings=settings)], RESULTS)
    assert outcome["status"] == "inconclusive"
    assert outcome["tallies"] == {
        "satisfied": 1,
        "violated": 0,
        "inconclusive": 1,
        "pending": 0,
    }
    assert "adjustedPValue" in outcome["settings"][0]["evidence"]


def test_point_and_documented_claims() -> None:
    point = {
        "kind": "point",
        "claimId": "P1",
        "description": "above chance",
        "sut": "a",
        "metric": "score",
        "direction": "greater",
        "threshold": 0.33,
        "scope": "global",
    }
    documented = {"kind": "documented", "claimId": "O1", "description": "new", "scope": "global"}
    first, second = decide([point, documented], RESULTS)
    assert first["status"] == "satisfied"
    assert second["status"] == "pending"
