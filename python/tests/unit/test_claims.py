"""The claims evaluator's outcome rules."""

from __future__ import annotations

from typing import Any

import pytest
from pydantic import ValidationError

from ppef.evaluators.claims import ClaimsEvaluator
from ppef.evaluators.observations import in_scope, metric_value
from ppef.statistical.mann_whitney import mann_whitney_u_test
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


def test_unknown_config_key_is_rejected() -> None:
    with pytest.raises(ValidationError):
        ClaimsEvaluatorConfig.model_validate({"claims": [claim()], "minObservation": 20})
    ClaimsEvaluatorConfig.model_validate({"$schema": "ppef.schema.json", "claims": [claim()]})


def test_repeated_setting_id_is_rejected_and_unselected_scope_warns() -> None:
    settings = [{"settingId": "s"}, {"settingId": "s"}]
    config = ClaimsEvaluatorConfig.model_validate({"claims": [claim(settings=settings)]})
    assert not ClaimsEvaluator().validate_config(config).valid
    for scope in ("caseClass", "parameterRange", "localStructure"):
        config = ClaimsEvaluatorConfig.model_validate({"claims": [claim(scope=scope)]})
        warnings = ClaimsEvaluator().validate_config(config).warnings
        assert warnings and "all cases" in warnings[0]


def test_excluded_cases_and_undefined_effect_size() -> None:
    extra = runs("a", [*HIGH, 1, 2])[6:]
    [outcome] = decide([claim()], RESULTS + extra)
    assert outcome["evidence"]["n"] == 6
    assert outcome["evidence"]["excludedCases"] == 2
    [independent] = decide(
        [claim(pairing="independent", pairingRationale="disjoint cases")],
        runs("a", [1] * 5) + runs("b", [0] * 5),
    )
    assert "effectSize" not in independent["evidence"]


def test_scope_and_metric_values_match_the_reference() -> None:
    assert metric_value({"metrics": {"score": True, "numeric": {"score": 2}}}, "score") == 2
    run = {"run": {"caseClass": "x", "config": {"flag": True, "none": None}}}
    assert not in_scope(run, {"flag": 1}, {})
    assert in_scope(run, {"none": None}, {})
    assert not in_scope(run, {"missing": None}, {})
    assert not in_scope(run, {}, {"flag": (0, 2)})


def test_mann_whitney_ties_and_tails() -> None:
    assert abs(mann_whitney_u_test([1, 2, 2, 3], [2, 3, 3, 4]).p_value - 0.129155) < 1e-5
    low = [float(i) for i in range(100)]
    assert mann_whitney_u_test(low, [v + 1000 for v in low]).p_value > 0
