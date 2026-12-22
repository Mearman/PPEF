/**
 * Standard normal distribution functions accurate to near double precision, including the far tails that p-values come from.
 *
 * `normalCDF` in `mann-whitney-u.ts` is the Abramowitz and Stegun approximation the conformance vectors pin; its absolute error makes small tail probabilities meaningless, so the inference procedures use these instead.
 */

const SERIES_LIMIT = 2.5;
const FRACTION_DEPTH = 80;

/**
 * Complementary error function.
 *
 * @param x - Any real number
 * @returns erfc(x)
 */
const erfc = (x: number): number => {
	if (x < 0) return 2 - erfc(-x);
	if (x < SERIES_LIMIT) {
		// Maclaurin series of erf
		let term = x;
		let total = x;
		for (let index = 1; Math.abs(term) > 1e-17 * Math.abs(total); index++) {
			term *= -(x * x) / index;
			total += term / (2 * index + 1);
		}
		return 1 - (2 / Math.sqrt(Math.PI)) * total;
	}
	// Laplace continued fraction, evaluated from the tail
	let fraction = x;
	for (let index = FRACTION_DEPTH; index > 0; index--) {
		fraction = x + index / 2 / fraction;
	}
	return Math.exp(-x * x) / (fraction * Math.sqrt(Math.PI));
};

/**
 * Standard normal cumulative distribution function.
 *
 * @param z - Z-score
 * @returns P(Z <= z)
 */
export const standardNormalCDF = (z: number): number => 0.5 * erfc(-z / Math.SQRT2);

/**
 * Inverse of the standard normal CDF (Acklam's rational approximation refined by one Halley step).
 *
 * @param p - Probability strictly between 0 and 1
 * @returns z such that P(Z <= z) = p
 * @throws {RangeError} When p is not strictly between 0 and 1
 */
export const standardNormalQuantile = (p: number): number => {
	if (!(p > 0 && p < 1)) {
		throw new RangeError(`Probability must lie strictly between 0 and 1, got ${String(p)}`);
	}
	const a = [
		-39.69683028665376, 220.9460984245205, -275.9285104469687, 138.357751867269, -30.66479806614716,
		2.506628277459239,
	];
	const b = [
		-54.47609879822406, 161.5858368580409, -155.6989798598866, 66.80131188771972,
		-13.28068155288572,
	];
	const c = [
		-0.007784894002430293, -0.3223964580411365, -2.400758277161838, -2.549732539343734,
		4.374664141464968, 2.938163982698783,
	];
	const d = [0.007784695709041462, 0.3224671290700398, 2.445134137142996, 3.754408661907416];
	const low = 0.02425;

	const tail = (q: number): number =>
		(((((c[0] * q + c[1]) * q + c[2]) * q + c[3]) * q + c[4]) * q + c[5]) /
		((((d[0] * q + d[1]) * q + d[2]) * q + d[3]) * q + 1);

	let x: number;
	if (p < low) {
		x = tail(Math.sqrt(-2 * Math.log(p)));
	} else if (p > 1 - low) {
		x = -tail(Math.sqrt(-2 * Math.log(1 - p)));
	} else {
		const q = p - 0.5;
		const r = q * q;
		x =
			((((((a[0] * r + a[1]) * r + a[2]) * r + a[3]) * r + a[4]) * r + a[5]) * q) /
			(((((b[0] * r + b[1]) * r + b[2]) * r + b[3]) * r + b[4]) * r + 1);
	}

	const error = standardNormalCDF(x) - p;
	const u = error * Math.sqrt(2 * Math.PI) * Math.exp((x * x) / 2);
	return x - u / (1 + (x * u) / 2);
};
