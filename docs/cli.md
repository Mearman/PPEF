# Command line and evaluators

The typical pipeline chains CLI commands: validate, run, aggregate, then evaluate. The commands below continue from the [README quick start](../README.md#quick-start), in its directory.

```
ppef validate config.json
    → ppef run config.json
        → ppef aggregate results.json
            → ppef evaluate results.json -t claims -c claims.json
```

## 1. Validate Configuration

Check an experiment config for errors before running:

```bash
ppef validate experiment.json
```

## 2. Preview Execution Plan

See what would run without executing (SUTs x cases x repetitions):

```bash
ppef plan experiment.json
```

## 3. Run an Experiment

Execute all SUTs against all cases with worker thread isolation:

```bash
ppef run experiment.json
ppef run experiment.json -o ./output -j 4 --verbose
ppef run experiment.json --unsafe-in-process  # No worker isolation (debugging only)
```

The output directory contains `<name>-results-<timestamp>.json` and (by default) `<name>-aggregates-<timestamp>.json`, where `<name>` is the experiment's name. The later commands call the results file `results.json`; after a single run of the quick start:

```bash
cp results/echo-results-*.json results.json
```

## 4. Aggregate Results

Compute summary statistics, pairwise comparisons, and rankings from raw results:

```bash
ppef aggregate results.json -o aggregates.json --compute-comparisons
```

Without `-o`, a `-results-` in the input's name becomes `-aggregates-`; any other name gets `-aggregates` appended (`results.json` gives `results-aggregates.json`).

## 5. Evaluate Results

Run evaluators against aggregated (or raw) results. Each evaluator type takes a JSON config file. Without `-o`, the output is `<input>-evaluation-<type>.json`, and with `-f latex` a `.tex` file named after the table.

### Claims: Test Explicit Hypotheses

Claims are decided from the raw results file, because every comparison is paired case by case:

```bash
ppef evaluate results.json -t claims -c claims.json -v
```

**claims.json**:

```json
{
  "claims": [
    {
      "claimId": "C001",
      "kind": "point",
      "description": "The echoed length is above zero",
      "sut": "echo",
      "metric": "length",
      "direction": "greater",
      "threshold": 0,
      "scope": "global"
    }
  ],
  "significanceLevel": 0.05
}
```

A claim comparing two subjects names both, and needs at least five cases run by each:

```json
{
  "claimId": "C002",
  "description": "Primary has greater accuracy than baseline",
  "sut": "primary-sut",
  "baseline": "baseline-sut",
  "metric": "accuracy",
  "direction": "greater",
  "scope": "global"
}
```

Each claim ends in one of four statuses: `satisfied`, `violated`, `inconclusive` or `pending`.

1. A claim whose runs have not been made (no run of the SUT, or of the baseline, in scope) is `pending`.
2. The runs in scope give one observation per case: the mean of the metric over that case's repetitions. A comparison uses the cases both SUTs ran.
3. An interval claim is `satisfied` when the bias-corrected bootstrap interval (10,000 seeded resamples) of the mean paired difference lies wholly beyond `threshold` (default 0) in the asserted `direction`, `violated` when it lies wholly on the other side, and `inconclusive` when it overlaps the threshold or there are fewer than five observations.
4. The Wilcoxon signed-rank p-value, its Benjamini-Hochberg adjustment within the claim's `family` (default: the metric) and Cohen's d_z are reported beside the status and never decide it. `significant` is true when the correction rejects the test and the interval excludes zero.

Other forms:

- **Absolute**: omit `baseline`; the interval is that of the SUT's own values against `threshold`.
- **Point** (`"kind": "point"`): the measured mean against a fixed reference value, such as chance accuracy.
- **Documented** (`"kind": "documented"`): adjudicated by a `documentation` block (`outcome`, `comparison`, `citations`), for example originality against prior work; `pending` without one.
- **Over settings** (`"settings": [{ "settingId": "...", "sut": "...", "parameterRanges": {} }]`): `satisfied` only if every setting is, `violated` only if every setting is, `pending` while any is, and otherwise `inconclusive`, with `tallies`.
- **Independent samples** (`"pairing": "independent"` with a `pairingRationale`): Mann-Whitney U, and the interval of the difference of means with each sample resampled on its own.

`scopeConstraints` matches the case class (`caseClass`) or run configuration keys, and `parameterRanges` selects inclusive ranges of configuration values. `secondarySignificanceLevel` adds the outcome at a stricter level. The config also takes `iterations`, `seed` and `minObservations` (at least five). An unknown key in a claims configuration is an error. `evidence.excludedCases` counts the cases that had runs but gave no observation (every run of one side failed, or the metric is missing), so a comparison over the survivors is visible as one.

Claims listed under `evaluators` in an experiment config are validated before any run and evaluated when `ppef run` finishes.

### Metrics: Threshold, Baseline, and Range Criteria

Evaluate metrics against fixed thresholds, baselines, or target ranges:

```bash
ppef evaluate aggregates.json -t metrics -c metrics-config.json
```

**metrics-config.json**:

```json
{
  "criteria": [
    {
      "criterionId": "short",
      "description": "Length under 1000",
      "type": "threshold",
      "metric": "length",
      "sut": "*",
      "threshold": { "operator": "lt", "value": 1000 }
    },
    {
      "criterionId": "length-range",
      "description": "Length in [1, 10]",
      "type": "target-range",
      "metric": "length",
      "sut": "*",
      "targetRange": {
        "min": 1,
        "max": 10,
        "minInclusive": true,
        "maxInclusive": true
      }
    }
  ]
}
```

`metric` is a name your metrics extractor produces. A criterion naming any other is `inconclusive`.

### Robustness: Sensitivity Under Perturbations

Measure how a metric varies under perturbations. Runs whose configuration has a `perturbation` key are the perturbed ones and the rest form the baseline, so results without that key have nothing to compare:

```bash
ppef evaluate results.json -t robustness -c robustness-config.json
```

**robustness-config.json**:

```json
{
  "metrics": ["executionTime", "accuracy"],
  "perturbations": ["edge-removal", "noise", "seed-shift"],
  "intensityLevels": [0.1, 0.2, 0.3, 0.4, 0.5],
  "runsPerLevel": 10
}
```

### Output Formats

All evaluators support JSON and LaTeX output:

```bash
ppef evaluate results.json -t claims -c claims.json -f latex
ppef evaluate aggregates.json -t metrics -c metrics-config.json -f json -o metrics-evaluation.json
```

## Inline Evaluators

Evaluator configs can be embedded directly in the experiment config via the optional `evaluators` field, making the config self-contained:

```json
{
  "experiment": { "name": "my-experiment" },
  "executor": { "repetitions": 10 },
  "suts": [ ... ],
  "cases": [ ... ],
  "metricsExtractor": { ... },
  "output": { "path": "./results" },
  "evaluators": [
    {
      "type": "claims",
      "config": {
        "claims": [ ... ]
      }
    }
  ]
}
```

## JSON Schema Validation

Experiment configs can reference the generated schema for IDE autocompletion:

```json
{
  "$schema": "./ppef.schema.json",
  "experiment": { ... }
}
```

Standalone evaluator configs reference schema `$defs`:

```json
{
  "$schema": "./ppef.schema.json#/$defs/ClaimsEvaluatorConfig",
  "claims": [ ... ]
}
```


## Where next

- [README](../README.md): installing PPEF and running a first experiment.
- [Cross-language specification](../spec/README.md): run IDs, statistical procedures and result shapes.
