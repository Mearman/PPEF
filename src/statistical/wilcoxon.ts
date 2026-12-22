/**
 * Wilcoxon signed-rank test for paired samples (Wilcoxon, 1945).
 */

import { standardNormalCDF } from "./normal.js";

/** Largest number of non-zero differences for which the p-value is computed exactly. */
export const WILCOXON_EXACT_LIMIT = 50;

/**
 * Result of a Wilcoxon signed-rank test.
 */
export interface WilcoxonResult {
	/** Smaller of the positive and negative rank sums */
	statistic: number;

	/** Two-sided p-value */
	pValue: number;

	/** Number of non-zero differences ranked */
	n: number;

	/** How the p-value was computed */
	method: "exact" | "normal";
}

/**
 * Exact lower and upper tail probabilities of the positive rank sum, over all 2^n assignments of signs to the observed (possibly tied) ranks.
 *
 * @param doubledRanks - Ranks multiplied by two, so that tied mid-ranks are integers
 * @param observed - Observed positive rank sum, doubled
 * @returns Two-sided p-value
 */
const exactPValue = (doubledRanks: number[], observed: number): number => {
	const total = doubledRanks.reduce((a, b) => a + b, 0);
	const probability = new Float64Array(total + 1);
	probability[0] = 1;
	for (const rank of doubledRanks) {
		for (let sum = total; sum >= 0; sum--) {
			probability[sum] = (probability[sum] + (sum >= rank ? probability[sum - rank] : 0)) / 2;
		}
	}
	let lower = 0;
	let upper = 0;
	for (const [sum, p] of probability.entries()) {
		if (sum <= observed) lower += p;
		if (sum >= observed) upper += p;
	}
	return Math.min(1, 2 * Math.min(lower, upper));
};

/**
 * Two-sided Wilcoxon signed-rank test on paired differences.
 *
 * Zero differences are dropped and tied absolute differences share their mean rank. The p-value is exact up to {@link WILCOXON_EXACT_LIMIT} non-zero differences and otherwise uses the normal approximation with a tie correction and no continuity correction.
 *
 * @param differences - One difference per matched pair
 * @returns Statistic and p-value; p = 1 when every difference is zero
 */
export const wilcoxonSignedRank = (differences: readonly number[]): WilcoxonResult => {
	const ranked = differences.filter((d) => d !== 0).sort((a, b) => Math.abs(a) - Math.abs(b));
	const n = ranked.length;
	if (n === 0) {
		return { statistic: 0, pValue: 1, n: 0, method: "exact" };
	}

	const doubledRanks: number[] = [];
	let tieTerm = 0;
	for (let start = 0; start < n;) {
		let end = start;
		while (end < n && Math.abs(ranked[end]) === Math.abs(ranked[start])) end++;
		const size = end - start;
		tieTerm += size ** 3 - size;
		for (let index = start; index < end; index++) {
			doubledRanks.push(start + end + 1);
		}
		start = end;
	}

	let doubledPositive = 0;
	for (const [index, difference] of ranked.entries()) {
		if (difference > 0) doubledPositive += doubledRanks[index];
	}
	const positive = doubledPositive / 2;
	const rankTotal = (n * (n + 1)) / 2;
	const statistic = Math.min(positive, rankTotal - positive);

	if (n <= WILCOXON_EXACT_LIMIT) {
		return { statistic, pValue: exactPValue(doubledRanks, doubledPositive), n, method: "exact" };
	}

	const variance = (n * (n + 1) * (2 * n + 1)) / 24 - tieTerm / 48;
	const z = (statistic - rankTotal / 2) / Math.sqrt(variance);
	return { statistic, pValue: Math.min(1, 2 * standardNormalCDF(z)), n, method: "normal" };
};
