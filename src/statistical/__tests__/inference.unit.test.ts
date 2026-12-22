/**
 * The inference procedures against the cross-language conformance vectors, whose values come from independent implementations (SciPy and NumPy).
 */

import { readFileSync } from "node:fs";
import { describe, it } from "node:test";
import { strict as assert } from "node:assert";

import { bootstrapIndependentDifferenceInterval, bootstrapMeanInterval } from "../bootstrap.js";
import { cohensDz } from "../effect-size.js";
import { benjaminiHochberg } from "../multiple-comparisons.js";
import { standardNormalCDF, standardNormalQuantile } from "../normal.js";
import { createRandom } from "../random.js";
import { wilcoxonSignedRank } from "../wilcoxon.js";

interface Vectors {
	tolerance: number;
	rng42: number[];
	ci: Record<string, { values: number[]; "95": [number, number]; "99": [number, number] }>;
	wilcoxon: Record<string, { differences: number[]; statistic: number; pValue: number }>;
	bh: { pValues: number[]; adjusted: number[] };
	normal: Record<string, number>;
	independent: { first: number[]; second: number[]; "95": [number, number] };
}

const vectors: Vectors = JSON.parse(
	readFileSync(
		new URL("../../../spec/conformance/inference-vectors.json", import.meta.url),
		"utf-8",
	),
);

const close = (actual: number, expected: number, message: string): void => {
	const scale = Math.max(Math.abs(expected), 1e-300);
	assert.ok(
		Math.abs(actual - expected) <= vectors.tolerance * Math.min(1, scale),
		`${message}: ${String(actual)} != ${String(expected)}`,
	);
};

describe("seeded generator", () => {
	it("reproduces the specified stream", () => {
		const next = createRandom(42);
		assert.deepEqual(
			vectors.rng42.map(() => next()),
			vectors.rng42,
		);
	});
});

describe("bias-corrected bootstrap", () => {
	for (const [name, vector] of Object.entries(vectors.ci)) {
		for (const level of ["95", "99"] as const) {
			it(`${name} at ${level}%`, () => {
				const interval = bootstrapMeanInterval(vector.values, { level: Number(level) / 100 });
				close(interval.lower, vector[level][0], "lower");
				close(interval.upper, vector[level][1], "upper");
			});
		}
	}

	it("gives the difference of two independent samples", () => {
		const { first, second } = vectors.independent;
		const interval = bootstrapIndependentDifferenceInterval(first, second);
		close(interval.lower, vectors.independent["95"][0], "lower");
		close(interval.upper, vectors.independent["95"][1], "upper");
	});

	it("collapses to the value of a constant sample, without rounding drift", () => {
		const interval = bootstrapMeanInterval([0.6, 0.6, 0.6, 0.6, 0.6]);
		assert.deepEqual([interval.lower, interval.upper], [0.6, 0.6]);
	});

	it("rejects an empty sample", () => {
		assert.throws(() => bootstrapMeanInterval([]), RangeError);
	});
});

describe("Wilcoxon signed-rank", () => {
	for (const [name, vector] of Object.entries(vectors.wilcoxon)) {
		it(name, () => {
			const result = wilcoxonSignedRank(vector.differences);
			assert.equal(result.statistic, vector.statistic);
			close(result.pValue, vector.pValue, "p");
		});
	}

	it("gives p = 1 when every difference is zero", () => {
		assert.equal(wilcoxonSignedRank([0, 0, 0]).pValue, 1);
	});
});

describe("Benjamini-Hochberg", () => {
	it("matches the adjusted p-values", () => {
		const { adjusted, rejected } = benjaminiHochberg(vectors.bh.pValues, 0.05);
		for (const [index, value] of adjusted.entries()) {
			close(value, vectors.bh.adjusted[index], `p[${String(index)}]`);
		}
		assert.deepEqual(rejected, [true, true, true, true, false, true]);
	});

	it("accepts an empty family", () => {
		assert.deepEqual(benjaminiHochberg([]), { adjusted: [], rejected: [] });
	});
});

describe("normal distribution", () => {
	for (const [z, expected] of Object.entries(vectors.normal)) {
		it(`CDF at ${z}, and its inverse`, () => {
			close(standardNormalCDF(Number(z)), expected, "cdf");
			if (Math.abs(Number(z)) < 5) {
				assert.ok(Math.abs(standardNormalQuantile(expected) - Number(z)) < 1e-8);
			}
		});
	}
});

describe("Cohen's d_z", () => {
	it("is the mean difference over its standard deviation", () => {
		close(cohensDz([1, 2, 3, 4]) ?? Number.NaN, 2.5 / Math.sqrt(5 / 3), "d_z");
	});

	it("is undefined when the differences do not vary", () => {
		assert.equal(cohensDz([2, 2, 2]), undefined);
		assert.equal(cohensDz([2]), undefined);
	});
});
