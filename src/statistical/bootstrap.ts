/**
 * Bias-corrected percentile bootstrap confidence intervals (Efron and Tibshirani, An Introduction to the Bootstrap, 1993).
 */

import { mean, sortedQuantile } from "./descriptive.js";
import { standardNormalCDF, standardNormalQuantile } from "./normal.js";
import { createRandom } from "./random.js";

/** Default number of bootstrap resamples. */
export const DEFAULT_BOOTSTRAP_ITERATIONS = 10_000;

/** Default seed of the resampling generator. */
export const DEFAULT_BOOTSTRAP_SEED = 42;

/** Default confidence level. */
export const DEFAULT_CONFIDENCE_LEVEL = 0.95;

/**
 * Settings of a bootstrap interval.
 */
export interface BootstrapOptions {
	/** Confidence level in (0, 1) */
	level?: number;

	/** Number of resamples */
	iterations?: number;

	/** Seed of the resampling generator */
	seed?: number;
}

/**
 * A confidence interval.
 */
export interface ConfidenceInterval {
	lower: number;
	upper: number;
	/** Confidence level in (0, 1) */
	level: number;
}

const resolve = (options: BootstrapOptions): Required<BootstrapOptions> => ({
	level: options.level ?? DEFAULT_CONFIDENCE_LEVEL,
	iterations: options.iterations ?? DEFAULT_BOOTSTRAP_ITERATIONS,
	seed: options.seed ?? DEFAULT_BOOTSTRAP_SEED,
});

/**
 * Draw one resample with replacement.
 *
 * @param values - Sample to draw from
 * @param next - Generator of unsigned 32-bit integers
 * @returns A sample of the same size
 */
const resample = (values: readonly number[], next: () => number): number[] =>
	Array.from(
		{ length: values.length },
		() => values[Math.floor((next() / 0x1_0000_0000) * values.length)],
	);

/**
 * Bias-corrected percentile interval from a bootstrap distribution.
 *
 * @param statistics - Statistic of each resample
 * @param observed - Statistic of the original sample
 * @param level - Confidence level
 * @returns The interval
 */
const biasCorrected = (
	statistics: Float64Array,
	observed: number,
	level: number,
): ConfidenceInterval => {
	const count = statistics.length;
	let below = 0;
	for (const statistic of statistics) {
		if (statistic < observed) below++;
	}
	// Clamped away from 0 and 1 so the quantile stays finite
	const proportion = Math.min(Math.max(below / count, 1 / (2 * count)), 1 - 1 / (2 * count));
	const bias = standardNormalQuantile(proportion);
	const tail = (1 - level) / 2;
	const sorted = statistics.sort();
	const at = (p: number): number =>
		sortedQuantile(sorted, standardNormalCDF(2 * bias + standardNormalQuantile(p)));
	return { lower: at(tail), upper: at(1 - tail), level };
};

/**
 * Bias-corrected bootstrap interval of the mean.
 *
 * For a paired comparison pass the paired differences, in a stable order: the resamples depend on the order of the values.
 *
 * @param values - At least one value
 * @param options - Level, resample count and seed
 * @returns The interval; both bounds are the mean when the values are all equal or there is only one
 * @throws {RangeError} When `values` is empty
 */
export const bootstrapMeanInterval = (
	values: readonly number[],
	options: BootstrapOptions = {},
): ConfidenceInterval => {
	if (values.length === 0) {
		throw new RangeError("Cannot bootstrap an empty sample");
	}
	const { level, iterations, seed } = resolve(options);
	if (values.every((v) => v === values[0])) {
		return { lower: values[0], upper: values[0], level };
	}
	const next = createRandom(seed);
	const statistics = new Float64Array(iterations);
	for (let index = 0; index < iterations; index++) {
		statistics[index] = mean(resample(values, next));
	}
	return biasCorrected(statistics, mean(values), level);
};

/**
 * Bias-corrected bootstrap interval of the difference of means of two independent samples, each resampled on its own.
 *
 * @param first - At least one value
 * @param second - At least one value
 * @param options - Level, resample count and seed
 * @returns The interval of mean(first) - mean(second)
 * @throws {RangeError} When either sample is empty
 */
export const bootstrapIndependentDifferenceInterval = (
	first: readonly number[],
	second: readonly number[],
	options: BootstrapOptions = {},
): ConfidenceInterval => {
	if (first.length === 0 || second.length === 0) {
		throw new RangeError("Cannot bootstrap an empty sample");
	}
	const { level, iterations, seed } = resolve(options);
	const next = createRandom(seed);
	const statistics = new Float64Array(iterations);
	for (let index = 0; index < iterations; index++) {
		const a = mean(resample(first, next));
		statistics[index] = a - mean(resample(second, next));
	}
	return biasCorrected(statistics, mean(first) - mean(second), level);
};
