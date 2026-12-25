# PPEF for JavaScript and TypeScript

The `ppef` package is the Rust implementation of PPEF compiled to WebAssembly. Subjects, cases, metrics extractors and custom evaluators are plain JavaScript, and cases hand subjects live objects.

```sh
npm install ppef
```

Node loads its own build (`^20.19.0 || >=22.12.0`), and `require("ppef")` works as well as `import`. Bundlers get the `bundler` build, which needs WebAssembly module support in the bundler. A browser without a bundler imports `ppef/web` and calls its default export once to load the module.

The fenced blocks below that name a file are complete programs; the package's tests run them against the packed package.

```json file=package.json
{
  "name": "ppef-consumer",
  "private": true,
  "type": "module"
}
```

## Running an experiment

A subject has an asynchronous `run`, a case loads its resource once, and the metrics extractor turns a result into named numbers. The resource reaches `run` as `inputs.input`, the same object the case returned.

```js file=library.mjs
import assert from "node:assert/strict";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  CaseRegistry,
  CheckpointManager,
  ClaimsEvaluator,
  EvaluatorRegistry,
  Executor,
  LaTeXRenderer,
  ResultCollector,
  SUTRegistry,
  aggregateResults,
  computeSummaryStats,
  mannWhitneyUTest,
} from "ppef";

class Graph {
  constructor(size) {
    this.size = size;
  }

  degreeSum() {
    return 2 * (this.size - 1);
  }
}

const suts = new SUTRegistry();
const register = (id, role, work) =>
  suts.register({ id, name: id, version: "1.0.0", role }, () => ({
    run: async (inputs) => ({ total: inputs.input.degreeSum(), work }),
  }));
register("fast", "primary", 1);
register("slow", "baseline", 9);

const cases = new CaseRegistry();
for (const size of [3, 5, 8, 13, 21, 34]) {
  cases.register({
    case: { caseId: `path-${size}`, caseClass: "path" },
    getInput: async () => new Graph(size),
    getInputs: () => ({}),
  });
}

const definitions = suts.list().map((id) => suts.getOrThrow(id));
const inputs = cases.list().map((id) => cases.getOrThrow(id));
const metrics = (result) => ({ total: result.total, work: result.work + result.total / 1000 });

const directory = mkdtempSync(join(tmpdir(), "ppef-docs-"));
const checkpoints = new CheckpointManager({ path: join(directory, "checkpoint.json") });
const executor = new Executor({ repetitions: 2, timeoutMs: 10_000 });
const seen = [];
const summary = await executor.execute(definitions, inputs, metrics, null, {
  onResult: async (result) => {
    await checkpoints.saveIncremental(result);
    seen.push(result.run.runId);
  },
});
assert.equal(summary.failedRuns, 0, JSON.stringify(summary.errors));
assert.equal(summary.results.length, 24);
assert.equal(seen.length, 24);
assert.equal(summary.results[0].correctness.matchesExpected, null);
assert.equal(await checkpoints.load(), true);
assert.equal(checkpoints.filterRemaining(executor.plan(definitions, inputs)).length, 0);
rmSync(directory, { recursive: true });

const collector = new ResultCollector();
collector.recordBatch(summary.results);
assert.equal(collector.query({ sut: "fast", predicate: (r) => r.metrics.numeric.total > 4 }).length, 10);

const aggregates = aggregateResults(summary.results);
assert.equal(aggregates.length, 2);
assert.equal(computeSummaryStats([1, 2, 3]).mean, 2);
assert.ok(mannWhitneyUTest([1, 2, 3], [4, 5, 6]).pValue > 0);

const claims = {
  claims: [
    {
      claimId: "C1",
      description: "fast does less work than slow",
      sut: "fast",
      baseline: "slow",
      metric: "work",
      direction: "less",
      scope: "global",
    },
  ],
};
const evaluator = new ClaimsEvaluator();
assert.equal(evaluator.validateConfig(claims).valid, true);
const evaluation = evaluator.evaluate(claims, { aggregates, rawResults: summary.results });
assert.equal(evaluation.data.evaluations[0].status, "satisfied");
assert.match(new LaTeXRenderer().renderEvaluation(evaluation).content, /tabular/);

const table = new LaTeXRenderer().renderTable(aggregates, {
  id: "work",
  filename: "work.tex",
  label: "tab:work",
  caption: "Work of {COUNT} subjects",
  columns: [
    { key: "sut", header: "Subject", align: "left" },
    { key: "work", header: "Work", align: "right", format: (value) => value.toFixed(1) },
  ],
  extractData: (all) => all.map((a) => ({ sut: a.sut, work: a.metrics.work.mean })),
  captionPlaceholders: { COUNT: (all) => String(all.length) },
});
assert.match(table.content, /Work of 2 subjects/);

const registry = new EvaluatorRegistry();
registry.registerBuiltIns();
registry.register({
  type: "custom",
  validateConfig: () => ({ valid: true }),
  evaluate: (_config, input) => ({
    type: "custom",
    version: "1.0.0",
    timestamp: new Date().toISOString(),
    data: { results: input.length },
  }),
  summarize: (output) => ({ total: output.data.results }),
});
const custom = registry.getOrThrow("custom");
assert.equal(custom.summarize(custom.evaluate({}, summary.results)).total, 24);

console.log(`library: ok ${summary.results.length} runs`);
```

```js file=require.cjs
const { createRandom, generateRunId } = require("ppef");

const random = createRandom(42);
const first = random.next();
if (!(first >= 0 && first < 1)) throw new Error("out of range");
if (generateRunId({ sutId: "a", caseId: "b" }).length !== 16) throw new Error("bad run id");
console.log("require: ok");
```

An external program is a subject too:

```js file=echo.mjs
process.stdin.pipe(process.stdout);
```

```js file=binary.mjs
import assert from "node:assert/strict";
import { BinarySut } from "ppef";

const sut = new BinarySut("echo", { command: process.execPath, args: ["echo.mjs"] });
assert.deepEqual(await sut.run({ size: 3 }), { size: 3 });
console.log("binary: ok");
```

## The command line

`ppef` runs the experiments that a configuration file describes, loading `.js` and `.mjs` modules with `require`, so a module may not use top-level `await`. Runs are spread over worker threads; `--jobs` sets how many.

```sh
npx ppef validate experiment.json
npx ppef run experiment.json --jobs 2
```

```json file=experiment.json
{
  "experiment": { "name": "string length" },
  "executor": { "repetitions": 3 },
  "suts": [
    {
      "id": "builtin",
      "module": "./sut.mjs",
      "exportName": "createSut",
      "registration": { "name": "Built-in length", "version": "1.0.0", "role": "primary" }
    }
  ],
  "cases": [
    { "id": "hello", "module": "./case.mjs", "exportName": "createCase" },
    { "id": "empty", "module": "./case.mjs", "exportName": "createEmptyCase" }
  ],
  "metricsExtractor": { "module": "./metrics.mjs", "exportName": "extract" },
  "output": { "path": "./results" }
}
```

```js file=sut.mjs
export function createSut() {
  return { run: async (inputs) => ({ length: inputs.input.text.length }) };
}
```

```js file=case.mjs
const make = (caseId, text) => () => ({
  case: { caseId, caseClass: "text" },
  getInput: async () => ({ text }),
  getInputs: () => ({}),
});

export const createCase = make("hello", "hello world");
export const createEmptyCase = make("empty", "");
```

```js file=metrics.mjs
export const extract = (result) => ({ length: result.length });
```

```js file=verify.mjs
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";

const file = readdirSync("results").find((name) => name.includes("-results-"));
const { results } = JSON.parse(readFileSync(`results/${file}`, "utf8"));
assert.equal(results.length, 6);
assert.deepEqual(results.map((r) => r.metrics.numeric.length).sort((a, b) => a - b), [0, 0, 0, 11, 11, 11]);
assert.ok(results.every((r) => r.correctness.producedOutput));
console.log("bin: ok");
```

## TypeScript

The declarations are generated from the Rust types.

```json file=tsconfig.json
{
  "compilerOptions": {
    "strict": true,
    "noEmit": true,
    "module": "nodenext",
    "target": "es2023",
    "lib": ["esnext", "dom"],
    "types": [],
    "skipLibCheck": false
  },
  "files": ["consumer.ts", "web-consumer.ts"]
}
```

```ts file=consumer.ts
import {
  Executor,
  SUTRegistry,
  aggregateResults,
  type CaseDefinition,
  type EvaluationResult,
  type ExecutionSummary,
  type MetricsExtractor,
  type SutDefinition,
} from "ppef";

interface Inputs {
  input: { text: string };
}

const registry = new SUTRegistry();
registry.register({ id: "a", name: "a", version: "1.0.0", role: "primary", config: {}, tags: [] }, () => ({
  run: async (inputs: Inputs) => ({ length: inputs.input.text.length }),
}));
const sut: SutDefinition = registry.getOrThrow("a");

const evaluationCase: CaseDefinition = {
  case: { caseId: "hello", inputs: {} },
  getInput: async () => ({ text: "hello" }),
  getInputs: () => ({}),
};
const metrics: MetricsExtractor = (result: { length: number }) => ({ length: result.length });

export async function run(): Promise<number[]> {
  const summary: ExecutionSummary = await new Executor({ repetitions: 2 }).execute(
    [sut],
    [evaluationCase],
    metrics,
    undefined,
    { onResult: (result: EvaluationResult) => result.run.runId },
  );
  const lengths: (number | undefined)[] = summary.results.map((r) => r.metrics.numeric?.["length"]);
  const means = aggregateResults(summary.results).map((a) => a.metrics["length"]?.mean ?? 0);
  return [...means, ...lengths.filter((n) => n !== undefined)];
}
```

```ts file=web-consumer.ts
import init, { computeSummaryStats } from "ppef/web";

export async function mean(values: number[]): Promise<number> {
  await init();
  return computeSummaryStats(new Float64Array(values)).mean;
}
```

## In a browser

Files, worker threads, git and external programs are Node's; everything else runs in the page.

```html file=browser/index.html
<!doctype html>
<meta charset="utf-8" />
<title>ppef</title>
<script type="module" src="./main.js"></script>
```

```js file=browser/main.js
import init, { Executor, aggregateResults } from "../node_modules/ppef/web/ppef.js";

async function main() {
  await init();
  const sut = {
    registration: { id: "double", name: "double", version: "1.0.0", role: "primary" },
    factory: () => ({ run: async (inputs) => ({ value: inputs.input.value * 2 }) }),
  };
  const evaluationCase = {
    case: { caseId: "one" },
    getInput: async () => ({ value: 21 }),
    getInputs: () => ({}),
  };
  const executor = new Executor({ repetitions: 3, timeoutMs: 10000 });
  const summary = await executor.execute([sut], [evaluationCase], (result) => result);
  const [aggregate] = aggregateResults(summary.results);
  const runtime = summary.results[0].provenance.runtime.platform;
  return `ok runs=${summary.successfulRuns} mean=${aggregate.metrics.value.mean} platform=${runtime}`;
}

main()
  .catch((error) => `error ${error.stack ?? error}`)
  .then((result) => fetch("/result", { method: "POST", body: result }));
```
