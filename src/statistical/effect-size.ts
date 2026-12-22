/**
 * Effect sizes for paired data.
 */

import { mean, sampleStd } from "./descriptive.js";

/**
 * Cohen's d_z: the mean of the paired differences over their standard deviation.
 *
 * Descriptive only: it never decides an outcome.
 *
 * @param differences - One difference per matched pair
 * @returns d_z, or undefined when there are fewer than two pairs or the differences do not vary
 */
export const cohensDz = (differences: readonly number[]): number | undefined => {
	if (differences.length < 2 || differences.every((d) => d === differences[0])) {
		return undefined;
	}
	return mean(differences) / sampleStd(differences);
};
