/**
 * Descriptive statistics shared by the inference procedures.
 */

/**
 * Sum with Neumaier compensation, the algorithm CPython's `sum` uses for floats, so both implementations agree to the last bit.
 *
 * @param values - Values to add
 * @returns The compensated sum, 0 for an empty array
 */
export const compensatedSum = (values: readonly number[]): number => {
	let high = 0;
	let low = 0;
	for (const value of values) {
		const total = high + value;
		low += Math.abs(high) >= Math.abs(value) ? high - total + value : value - total + high;
		high = total;
	}
	return Number.isFinite(low) ? high + low : high;
};

/**
 * Arithmetic mean.
 *
 * @param values - At least one value
 * @returns The mean, NaN for an empty array
 */
export const mean = (values: readonly number[]): number => compensatedSum(values) / values.length;

/**
 * Sample standard deviation (denominator n - 1).
 *
 * @param values - At least two values
 * @returns The standard deviation
 */
export const sampleStd = (values: readonly number[]): number => {
	const centre = mean(values);
	return Math.sqrt(compensatedSum(values.map((v) => (v - centre) ** 2)) / (values.length - 1));
};

/**
 * Quantile of sorted values by linear interpolation between order statistics.
 *
 * @param sorted - At least one value, in ascending order
 * @param probability - Quantile in [0, 1]
 * @returns The interpolated quantile
 */
export const sortedQuantile = (sorted: ArrayLike<number>, probability: number): number => {
	const position = probability * (sorted.length - 1);
	const lower = Math.floor(position);
	const upper = Math.min(lower + 1, sorted.length - 1);
	return sorted[lower] + (sorted[upper] - sorted[lower]) * (position - lower);
};
