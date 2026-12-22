/**
 * The claims evaluator's outcome rules.
 */

import { describe, it } from "node:test";
import { strict as assert } from "node:assert";

import { ClaimsEvaluator } from "../../evaluators/claims-evaluator.js";
import { createMockResult } from "../test-helpers.js";
import { ClaimsEvaluatorConfigSchema } from "../../cli/evaluator-schemas.js";
import { Executor } from "../../executor/executor.js";
import type { CaseDefinition } from "../../types/case.js";
import type { SutDefinition } from "../../types/sut.js";
import type {
	ClaimEvaluation,
	DocumentedClaim,
	EvaluationClaim,
	IntervalClaim,
} from "../../types/claims.js";
import type { ClaimsEvaluatorConfig } from "../../types/evaluator.js";
import type { EvaluationResult } from "../../types/result.js";

const evaluator = new ClaimsEvaluator();

/** One run per value, on cases case-0, case-1, and so on. */
const runs = (
	sut: string,
	values: number[],
	extra: { caseClass?: string; config?: Record<string, number> } = {},
): EvaluationResult[] =>
	values.map((value, index) =>
		createMockResult({
			run: {
				runId: `${sut}-${String(index)}-${JSON.stringify(extra)}`,
				sut,
				sutRole: "primary",
				caseId: `case-${String(index)}`,
				...extra,
			},
			metrics: { numeric: { score: value } },
		}),
	);

const claim = (overrides: Partial<IntervalClaim> = {}): IntervalClaim => ({
	claimId: "C1",
	description: "a beats b",
	sut: "a",
	baseline: "b",
	metric: "score",
	direction: "greater",
	scope: "global",
	...overrides,
});

const decide = (
	claims: EvaluationClaim[],
	rawResults: EvaluationResult[],
	config: Partial<ClaimsEvaluatorConfig> = {},
): ClaimEvaluation[] =>
	evaluator.evaluate({ claims, ...config }, { aggregates: [], rawResults }).data.evaluations;

const high = [10, 11, 12, 13, 14, 15];
const low = [1, 3, 2, 5, 4, 6];

describe("interval rule on a paired comparison", () => {
	const results = [...runs("a", high), ...runs("b", low)];

	it("is satisfied when the interval lies beyond the threshold in the asserted direction", () => {
		const [outcome] = decide([claim()], results);
		assert.equal(outcome.status, "satisfied");
		assert.ok(outcome.evidence);
		assert.equal(outcome.evidence.n, 6);
		assert.equal(outcome.evidence.test, "wilcoxon-signed-rank");
		assert.equal(outcome.evidence.pValue, 0.03125);
		assert.equal(outcome.evidence.significant, true);
		assert.ok((outcome.evidence.interval?.lower ?? 0) > 0);
	});

	it("is violated when the interval lies wholly on the other side", () => {
		assert.equal(decide([claim({ direction: "less" })], results)[0].status, "violated");
		assert.equal(decide([claim({ threshold: 20 })], results)[0].status, "violated");
	});

	it("reads a threshold as a value of the signed difference for 'less'", () => {
		const [outcome] = decide(
			[claim({ sut: "b", baseline: "a", direction: "less", threshold: -5 })],
			results,
		);
		assert.equal(outcome.status, "satisfied");
	});

	it("is inconclusive when the interval overlaps the threshold", () => {
		const [outcome] = decide([claim({ threshold: 9 })], results);
		assert.equal(outcome.status, "inconclusive");
	});

	it("is inconclusive below five pairs, recording n", () => {
		const [outcome] = decide([claim()], [...runs("a", high.slice(0, 4)), ...runs("b", low)]);
		assert.equal(outcome.status, "inconclusive");
		assert.equal(outcome.evidence?.n, 4);
		assert.equal(outcome.evidence.adjustedPValue, undefined);
	});

	it("is inconclusive, not pending, when runs yield no value", () => {
		const [outcome] = decide([claim({ metric: "absent" })], results);
		assert.equal(outcome.status, "inconclusive");
		assert.equal(outcome.evidence?.n, 0);
	});

	it("is pending when a side has no runs", () => {
		const [outcome] = decide([claim()], runs("a", high));
		assert.equal(outcome.status, "pending");
		assert.match(outcome.pendingReason ?? "", /b/);
	});

	it("does not let effect size decide", () => {
		const noisy = [...runs("a", [1.1, 2.1, 3.1, 4.1, 5.1]), ...runs("b", [1, 2, 3, 4, 5])];
		assert.equal(decide([claim()], noisy)[0].status, "satisfied");
	});

	it("averages repetitions of a case into one observation", () => {
		const [outcome] = decide([claim()], [...results, ...runs("a", high, { config: { rep: 2 } })]);
		assert.equal(outcome.evidence?.n, 6);
	});

	it("does not depend on the order of the runs", () => {
		assert.deepEqual(decide([claim()], [...results].reverse()), decide([claim()], results));
	});

	it("reports the outcome at a secondary level without letting it decide", () => {
		const [outcome] = decide([claim()], results, { secondarySignificanceLevel: 0.01 });
		assert.equal(outcome.status, "satisfied");
		assert.equal(outcome.evidence?.secondary?.interval.level, 0.99);
	});

	it("honours a higher observation floor", () => {
		const [outcome] = decide([claim()], results, { minObservations: 10 });
		assert.equal(outcome.status, "inconclusive");
	});

	it("requires raw results", () => {
		assert.throws(
			() => evaluator.evaluate({ claims: [claim()] }, { aggregates: [] }),
			/rawResults/,
		);
	});
});

describe("correction within families", () => {
	const results = [
		...runs("a", high),
		...runs("b", low),
		...runs("c", [10.5, 10.5, 12.5, 12.5, 14.5, 14.5]),
	];
	const claims = [claim(), claim({ claimId: "C2", baseline: "c" })];

	it("adjusts p-values within one metric", () => {
		const [first, second] = decide(claims, results);
		assert.ok((first.evidence?.adjustedPValue ?? 0) >= (first.evidence?.pValue ?? 1));
		assert.equal(second.evidence?.significant, false);
	});

	it("keeps separate families apart", () => {
		const [first] = decide(
			[claim({ family: "one" }), claim({ claimId: "C2", baseline: "c" })],
			results,
		);
		assert.equal(first.evidence?.adjustedPValue, first.evidence?.pValue);
	});
});

describe("absolute claim", () => {
	const absolute = claim({ baseline: undefined, threshold: 5 });

	it("bootstraps the mean of the values against the threshold", () => {
		const [outcome] = decide([absolute], runs("a", high));
		assert.equal(outcome.status, "satisfied");
		assert.equal(outcome.evidence?.pValue, undefined);
	});

	it("is inconclusive below five observations", () => {
		assert.equal(decide([absolute], runs("a", [10, 11]))[0].status, "inconclusive");
	});
});

describe("validity scope", () => {
	const results = [
		...runs("a", high, { caseClass: "large", config: { budget: 10 } }),
		...runs("a", low, { caseClass: "small", config: { budget: 100 } }),
	];
	const absolute = claim({ baseline: undefined, threshold: 8 });

	it("selects case classes", () => {
		const [outcome] = decide([{ ...absolute, scopeConstraints: { caseClass: "large" } }], results);
		assert.equal(outcome.status, "satisfied");
	});

	it("selects parameter ranges", () => {
		const [outcome] = decide([{ ...absolute, parameterRanges: { budget: [50, 200] } }], results);
		assert.equal(outcome.status, "violated");
	});

	it("selects configuration values", () => {
		const [outcome] = decide([{ ...absolute, scopeConstraints: { budget: 10 } }], results);
		assert.equal(outcome.status, "satisfied");
	});

	it("is pending when nothing is in scope", () => {
		const [outcome] = decide([{ ...absolute, scopeConstraints: { caseClass: "none" } }], results);
		assert.equal(outcome.status, "pending");
	});
});

describe("claim over several settings", () => {
	const results = [...runs("a", high), ...runs("z", low)];
	const over = (...suts: string[]): IntervalClaim =>
		claim({
			baseline: undefined,
			threshold: 8,
			settings: suts.map((sut) => ({ settingId: sut, sut })),
		});

	it("is satisfied only if every setting is", () => {
		const [outcome] = decide([over("a")], results);
		assert.equal(outcome.status, "satisfied");
	});

	it("is violated only if every setting is", () => {
		assert.equal(decide([over("z")], results)[0].status, "violated");
	});

	it("is inconclusive when settings disagree, with tallies", () => {
		const [outcome] = decide([over("a", "z")], results);
		assert.equal(outcome.status, "inconclusive");
		assert.deepEqual(outcome.tallies, { satisfied: 1, violated: 1, inconclusive: 0, pending: 0 });
	});

	it("is pending while any setting has no runs", () => {
		assert.equal(decide([over("a", "unrun")], results)[0].status, "pending");
	});
});

describe("point claim", () => {
	const point: EvaluationClaim = {
		kind: "point",
		claimId: "P1",
		description: "better than chance",
		sut: "a",
		metric: "score",
		direction: "greater",
		threshold: 0.33,
		scope: "global",
	};

	it("checks the measured mean against the reference, at any n", () => {
		assert.equal(decide([point], runs("a", [0.9]))[0].status, "satisfied");
		assert.equal(decide([point], runs("a", [0.33]))[0].status, "violated");
	});

	it("is pending without runs", () => {
		assert.equal(decide([point], [])[0].status, "pending");
	});
});

describe("documented claim", () => {
	const documented: DocumentedClaim = {
		kind: "documented",
		claimId: "O1",
		description: "new",
		scope: "global",
	};

	it("is pending without a documented comparison", () => {
		assert.equal(decide([documented], [])[0].status, "pending");
	});

	it("takes the documented outcome", () => {
		const withEvidence: DocumentedClaim = {
			...documented,
			documentation: { outcome: "satisfied", comparison: "Absent from X", citations: ["X"] },
		};
		assert.equal(decide([withEvidence], [])[0].status, "satisfied");
	});
});

describe("configuration and summary", () => {
	it("rejects an independent comparison without a rationale, and duplicate identifiers", () => {
		const validation = evaluator.validateConfig({
			claims: [claim({ pairing: "independent" }), claim()],
		});
		assert.equal(validation.valid, false);
		assert.equal(validation.errors?.length, 2);
	});

	it("rejects an observation floor below five", () => {
		assert.equal(evaluator.validateConfig({ claims: [], minObservations: 2 }).valid, false);
	});

	it("tests independent samples with Mann-Whitney U", () => {
		const [outcome] = decide(
			[claim({ pairing: "independent", pairingRationale: "different inputs" })],
			[...runs("a", high), ...runs("b", low)],
		);
		assert.equal(outcome.status, "satisfied");
		assert.equal(outcome.evidence?.test, "mann-whitney-u");
	});

	it("counts the four outcomes", () => {
		const output = evaluator.evaluate(
			{ claims: [claim(), claim({ claimId: "C2", sut: "unrun" })] },
			{ aggregates: [], rawResults: [...runs("a", high), ...runs("b", low)] },
		);
		assert.equal(output.data.summary.satisfied, 1);
		assert.equal(output.data.summary.pending, 1);
		assert.equal(evaluator.summarize(output).additional?.pending, 1);
	});
});

describe("runs made through the executor", () => {
	const sut = (id: string, fails: boolean): SutDefinition<unknown, number> => ({
		registration: {
			id,
			name: id,
			version: "1.0.0",
			role: "primary",
			config: { budget: 10 },
			tags: [],
		},
		factory: () => ({
			id,
			config: {},
			run: async () => {
				if (fails) throw new Error("boom");
				return 1;
			},
		}),
	});
	const testCase: CaseDefinition = {
		case: { caseId: "case-0", inputs: {} },
		getInput: async () => ({}),
		getInputs: () => ({}),
	};

	it("records a failed run, so its claim is inconclusive and not pending", async () => {
		const executor = new Executor<unknown, unknown, number>({ forceInProcess: true });
		const summary = await executor.execute(
			[sut("a", true), sut("b", false)],
			[testCase],
			(value) => ({ score: value }),
		);
		const [outcome] = decide([claim()], summary.results);
		assert.equal(outcome.status, "inconclusive");
		assert.equal(summary.failedRuns, 1);
	});

	it("records the SUT's configuration, so a claim can be scoped by it", async () => {
		const executor = new Executor<unknown, unknown, number>({ forceInProcess: true });
		const summary = await executor.execute([sut("b", false)], [testCase], (value) => ({
			score: value,
		}));
		const inScope = claim({
			sut: "b",
			baseline: undefined,
			parameterRanges: { budget: [5, 20] },
		});
		assert.equal(decide([inScope], summary.results)[0].status, "inconclusive");
	});
});

describe("misspelt or ambiguous configuration", () => {
	const results = [...runs("a", high), ...runs("b", low)];

	it("rejects an unknown key of the claims configuration", () => {
		const parsed = ClaimsEvaluatorConfigSchema.safeParse({
			claims: [claim()],
			minObservation: 20,
		});
		assert.equal(parsed.success, false);
	});

	it("accepts $schema in a claims configuration file", () => {
		const parsed = ClaimsEvaluatorConfigSchema.safeParse({
			$schema: "ppef.schema.json",
			claims: [claim()],
		});
		assert.equal(parsed.success, true);
	});

	it("rejects a repeated settingId", () => {
		const validation = evaluator.validateConfig({
			claims: [claim({ settings: [{ settingId: "s" }, { settingId: "s" }] })],
		});
		assert.equal(validation.valid, false);
	});

	it("warns when a narrower scope selects no runs apart from others", () => {
		for (const scope of ["caseClass", "parameterRange", "localStructure"] as const) {
			const validation = evaluator.validateConfig({ claims: [claim({ scope })] });
			assert.match((validation.warnings ?? []).join(), /all cases/);
		}
		const selected = evaluator.validateConfig({
			claims: [claim({ scope: "caseClass", scopeConstraints: { caseClass: "large" } })],
		});
		assert.equal(selected.warnings, undefined);
	});

	it("counts the cases left out of a comparison", () => {
		const [outcome] = decide([claim()], [...results, ...runs("a", [...high, 1, 2]).slice(6)]);
		assert.equal(outcome.evidence?.n, 6);
		assert.equal(outcome.evidence.excludedCases, 2);
		assert.equal(decide([claim()], results)[0].evidence?.excludedCases, undefined);
	});

	it("gives no effect size for independent samples that do not vary", () => {
		const [outcome] = decide(
			[claim({ pairing: "independent", pairingRationale: "disjoint cases" })],
			[...runs("a", [1, 1, 1, 1, 1]), ...runs("b", [0, 0, 0, 0, 0])],
		);
		assert.equal(outcome.evidence?.effectSize, undefined);
	});
});
