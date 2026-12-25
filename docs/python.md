# PPEF for Python

```sh
pip install ppef-eval
```

The distribution is `ppef-eval` and the import name is `ppef`. It needs CPython 3.10 or later, ships type stubs, and installs a `ppef` command. (`ppef` on PyPI is an unrelated project.)

The programs below are complete and are run against the built package in CI. Put them in one directory.

## Subjects

A subject factory takes a configuration dictionary and returns an object, or a dictionary, with a `run(inputs)` function, which may be `async`. `inputs` is what the case's `getInputs` returns, with the case's resource added as `inputs["input"]`.

```python file=sut.py
import asyncio
from typing import Any


class Exact:
    def run(self, inputs: dict[str, Any]) -> dict[str, Any]:
        graph = inputs["input"]
        return {"degree": max(graph.degree(node) for node in graph.nodes()), "true": graph.maximum}


class FirstNode:
    async def run(self, inputs: dict[str, Any]) -> dict[str, Any]:
        await asyncio.sleep(0)
        graph = inputs["input"]
        return {"degree": graph.degree(0), "true": graph.maximum}


def create_exact(config: dict[str, Any]) -> Exact:
    return Exact()


def create_first_node(config: dict[str, Any]) -> FirstNode:
    return FirstNode()
```

## Cases

A case's resource may be any live object. In a module named by a configuration file, the export returns a `ppef.Case`, or a dictionary with `case`, `getInput` and `getInputs` as in the [cross-language specification](../spec/README.md).

```python file=case.py
from typing import Any


class Star:
    """A star centred on node 1."""

    def __init__(self, leaves: int) -> None:
        self.edges = [(1, leaf) for leaf in (0, *range(2, leaves + 1))]
        self.maximum = leaves

    def nodes(self) -> set[int]:
        return {node for edge in self.edges for node in edge}

    def degree(self, node: int) -> int:
        return sum(node in edge for edge in self.edges)


def create_small() -> dict[str, Any]:
    return {
        "case": {"caseId": "star-4", "caseClass": "star", "inputs": {}},
        "getInput": lambda: Star(4),
        "getInputs": lambda: {},
    }


def create_large() -> dict[str, Any]:
    return {
        "case": {"caseId": "star-9", "caseClass": "star", "inputs": {}},
        "getInput": lambda: Star(9),
        "getInputs": lambda: {},
    }
```

## Metrics

A metrics extractor turns a subject's result into named numbers.

```python file=metrics.py
from typing import Any


def extract(result: dict[str, Any]) -> dict[str, float]:
    return {"accuracy": result["degree"] / result["true"]}
```

## Running from a configuration file

A configuration names `.py` files and their exports, relative to the file itself. Each file is imported on its own, so it cannot import its neighbours unless their directory is on `sys.path`.

```json file=experiment.json
{
  "experiment": { "name": "maximum-degree" },
  "executor": { "repetitions": 2 },
  "suts": [
    {
      "id": "exact",
      "module": "./sut.py",
      "exportName": "create_exact",
      "registration": { "name": "Exact", "version": "1.0.0", "role": "primary" }
    },
    {
      "id": "first-node",
      "module": "./sut.py",
      "exportName": "create_first_node",
      "registration": { "name": "First node", "version": "1.0.0", "role": "baseline" }
    }
  ],
  "cases": [
    { "id": "star-4", "module": "./case.py", "exportName": "create_small" },
    { "id": "star-9", "module": "./case.py", "exportName": "create_large" }
  ],
  "metricsExtractor": { "module": "./metrics.py", "exportName": "extract" },
  "output": { "path": "./results" }
}
```

```sh
ppef validate experiment.json
ppef run experiment.json -j 2
```

`ppef run` shards the runs over spawned worker processes, so that CPU-bound subjects run in parallel and a crashing subject does not take the command down. Each worker imports the modules afresh. `--unsafe-in-process` runs everything in one process.

```python file=check_results.py
import json
from pathlib import Path

[path] = Path("results").glob("maximum-degree-results-*.json")
results = json.loads(path.read_text(encoding="utf-8"))["results"]
assert len(results) == 8, results
assert all(result["correctness"] is not None for result in results)
accuracy = {result["run"]["sut"]: result["metrics"]["numeric"]["accuracy"] for result in results}
assert accuracy["exact"] == 1.0 and accuracy["first-node"] < 1.0, accuracy
print("check_results.py: passed")
```

## Library use

`ppef.run_experiment` takes Python objects and runs in the calling process. Live resources are passed to subjects as they are.

```python file=library.py
import asyncio
from typing import Any

import ppef
from case import Star
from metrics import extract
from sut import create_exact, create_first_node


def star_case(leaves: int) -> ppef.Case:
    async def load() -> Star:
        await asyncio.sleep(0)
        return Star(leaves)

    return ppef.Case(f"star-{leaves}", load, lambda: {}, case_class="star")


class SuccessRate:
    """A custom evaluator: the fraction of each subject's runs that reach a minimum accuracy."""

    evaluation_type = "success-rate"
    version = "1.0.0"

    def validate_config(self, config: dict[str, Any]) -> list[str]:
        return [] if "minimum" in config else ["minimum is required"]

    def evaluate(self, config: dict[str, Any], context: dict[str, Any]) -> dict[str, Any]:
        reached: dict[str, list[bool]] = {}
        for result in context["rawResults"]:
            accuracy = result["metrics"]["numeric"]["accuracy"]
            reached.setdefault(result["run"]["sut"], []).append(accuracy >= config["minimum"])
        return {"rates": {sut: sum(flags) / len(flags) for sut, flags in reached.items()}}

    def summarize(self, output: dict[str, Any]) -> dict[str, Any]:
        rates = output["data"]["rates"].values()
        return {"total": len(rates), "passed": sum(rate == 1 for rate in rates)}


def main() -> None:
    suts = [
        ppef.Sut("exact", create_exact),
        ppef.Sut("first-node", create_first_node, role="baseline"),
    ]
    cases = [star_case(leaves) for leaves in range(3, 9)]
    seen: list[str] = []

    planned = ppef.plan_experiment(suts, cases)
    summary = ppef.run_experiment(
        suts,
        cases,
        extract,
        concurrency=4,
        timeout_ms=10_000,
        continue_on_error=False,
        on_result=lambda result: seen.append(result["run"]["runId"]),
    )
    results = summary["results"]
    assert summary["successfulRuns"] == 12, summary["errors"]
    assert sorted(seen) == sorted(run["runId"] for run in planned)
    assert all(ppef.validate_result(result)["valid"] for result in results)

    claims = ppef.evaluate(
        "claims",
        {
            "claims": [
                {
                    "claimId": "C001",
                    "description": "Exact is more accurate than first-node",
                    "sut": "exact",
                    "baseline": "first-node",
                    "metric": "accuracy",
                    "direction": "greater",
                    "scope": "global",
                }
            ]
        },
        results=results,
    )
    assert claims["summary"]["passed"] == 1, claims
    assert "tabular" in ppef.render_latex(claims["output"])["content"]

    custom = ppef.evaluate(SuccessRate(), {"minimum": 0.9}, results=results)
    assert custom["output"]["data"]["rates"] == {"exact": 1.0, "first-node": 0.0}, custom
    assert custom["summary"]["passed"] == 1, custom
    try:
        ppef.evaluate(SuccessRate(), {}, results=results)
    except ValueError as error:
        assert "minimum is required" in str(error)
    else:
        raise AssertionError("an invalid configuration was accepted")

    aggregates = ppef.aggregate_results(results, compute_comparisons=True)
    assert [aggregate["sut"] for aggregate in aggregates] == ["exact", "first-node"]
    assert ppef.compute_rankings(results, "accuracy")[0]["result"]["run"]["sut"] == "exact"
    assert ppef.compute_summary_stats([1.0, 2.0, 3.0])["median"] == 2.0

    assert ppef.wilcoxon_signed_rank([1.0, 2.0, 3.0, 4.0, 5.0, 6.0])["pValue"] < 0.05
    interval = ppef.bootstrap_mean_interval([1.0, 2.0, 3.0, 4.0, 5.0], iterations=200, seed=1.0)
    assert interval["lower"] <= 3.0 <= interval["upper"], interval
    assert ppef.Random(1.0).next_u32() == ppef.Random(1.0).next_u32()

    from_file = ppef.run_config("experiment.json")
    assert from_file["successfulRuns"] == 8, from_file["errors"]

    failures = ppef.run_experiment(
        [ppef.Sut("broken", lambda config: {"run": lambda inputs: 1 / 0})],
        cases[:1],
        extract,
    )
    assert failures["errors"][0]["error"] == "division by zero", failures["errors"]

    assert ppef.run_cli(["validate", "missing.json"]) == 1
    print("library.py: passed")


if __name__ == "__main__":
    main()
```

## Notes

- Results, summaries and aggregates are dictionaries with the field names of the results files (`runId`, `caseClass`), described by `ppef.ppef_schema()`. A non-finite number inside them is `None`.
- `timeout_ms` cancels an `async` run. A plain function cannot be interrupted while it runs.
- `async` subjects and loaders run on an event loop that `ppef` owns on a background thread, so `ppef` can be called while another event loop is running, though the call blocks it. It cannot be called from inside an `async` subject.
- `ppef.run_cli(["run", ...])` starts worker processes, so call it under `if __name__ == "__main__":`.
- A custom evaluator is used through `ppef.evaluate`; configuration files can name only the built-in ones.
